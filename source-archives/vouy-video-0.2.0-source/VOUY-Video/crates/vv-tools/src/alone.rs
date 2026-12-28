//! The time without a window. What an agent makes then is a film of its own: it is written down as it grows, and the person
//! is offered it when a window opens. It never takes the place of the film that the person has open.

use crate::{App, Kind, tools};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vv_core::{Project, TrackKind};
use vv_core::persist::Autosave;
use vv_engine::{Event, Folders, Seen, Subscription};

/// How often a window looks for new offers.
const LOOK: Duration = Duration::from_secs(1);

/// A film that an agent made or changed while it worked without a window.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FilmOffer {
    pub id: String,
    pub who: String,
    /// The agent showed a key, so the name is its own.
    pub proven: bool,
    pub colour: u8,
    /// The name of the film.
    pub film: String,
    /// The project file it was saved to.
    pub path: Option<PathBuf>,
    /// There is work in it that no project file has.
    pub unsaved: bool,
    /// Where that work is kept. `Session::leftovers` may name the same file, and it is shown once.
    pub copy: Option<PathBuf>,
    /// The agent began it. False for a film that was there before and that the agent changed.
    pub made: bool,
    /// This window has the project file of the film open, without these changes.
    pub open_here: bool,
    /// The last change, in seconds since 1970.
    pub time: u64,
    /// Length of the longest sequence, the clips a person sees in it, and the files of the film.
    pub seconds: f64,
    pub clips: usize,
    pub media: usize,
    /// One sentence and a question, ready to be shown.
    pub text: String,
}

/// What stands in the data folder about one film.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Note {
    who: String,
    proven: bool,
    colour: u8,
    film: String,
    path: Option<PathBuf>,
    unsaved: bool,
    made: bool,
    time: u64,
    seconds: f64,
    clips: usize,
    media: usize,
    /// The session that made it. The names of its copies of unsaved work begin with this.
    session: String,
    /// The agent works somewhere else now. Before that, the film is offered only when the program that made it is gone.
    ready: bool,
    /// The person said no.
    #[serde(default)]
    dismissed: bool,
}

fn place(folders: &Folders) -> PathBuf {
    folders.data.join("alone")
}

fn copies(folders: &Folders) -> PathBuf {
    folders.data.join("autosave")
}

fn note_file(folders: &Folders, id: &str) -> Option<PathBuf> {
    let plain = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    plain.then(|| place(folders).join(format!("{id}.json")))
}

fn read(folders: &Folders, id: &str) -> Option<Note> {
    serde_json::from_slice(&std::fs::read(note_file(folders, id)?).ok()?).ok()
}

fn forget(folders: &Folders, id: &str) {
    if let Some(file) = note_file(folders, id) {
        let _ = std::fs::remove_file(file);
    }
}

/// The newest copy of unsaved work of a session.
fn copy_of(folders: &Folders, session: &str) -> Option<PathBuf> {
    let begin = format!("{session}_");
    let all = std::fs::read_dir(copies(folders)).ok()?.flatten().map(|e| e.path());
    all.filter(|p| p.extension().is_some_and(|e| e == "autosave") && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(&begin))).max()
}

/// What opening an offer reads: a copy of unsaved work, or the project file.
enum Source {
    Copy(PathBuf),
    Saved(PathBuf),
}

/// Where a film is. None when its program still works on it, or when nothing is left of it.
fn source(folders: &Folders, note: &Note) -> Result<Source, bool> {
    if !note.ready && Autosave::new(copies(folders), 1).is_running(&note.session) {
        return Err(true);
    }
    // A program that was killed could not write down its last changes, but it may have kept a copy with them.
    let copy = if note.unsaved || !note.ready { copy_of(folders, &note.session) } else { None };
    match (copy, note.path.clone().filter(|p| p.is_file())) {
        (Some(copy), _) => Ok(Source::Copy(copy)),
        (None, Some(saved)) => Ok(Source::Saved(saved)),
        (None, None) => Err(false),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

/// The sequence that stands for the film: the longest one.
fn longest(p: &Project) -> Option<(&vv_core::Sequence, f64)> {
    let all = p.sequences.iter().map(|s| (&**s, s.settings.rate.seconds(s.duration())));
    all.reduce(|a, b| if b.1 > a.1 { b } else { a })
}

/// Clips as a person counts them: the picture and the sound of one source are one, and so are the layers of one title.
/// Lines of captions are no clips.
fn clips_seen(s: &vv_core::Sequence) -> usize {
    let mut seen = std::collections::HashSet::new();
    for c in s.tracks.iter().filter(|t| t.kind != TrackKind::Caption).flat_map(|t| &t.clips) {
        let title = c.group.filter(|_| c.made.is_some());
        seen.insert(match (title, c.link) {
            (Some(g), _) => ("title", g),
            (None, Some(l)) => ("link", l),
            _ => ("clip", c.id),
        });
    }
    seen.len()
}

impl App {
    /// The films that agents made while no window was open, newest first. Nothing is read of the films themselves, so this is
    /// cheap.
    pub fn film_offers(&self) -> Vec<FilmOffer> {
        let folders = self.session.folders();
        let open = self.session.path();
        let mut found = vec![];
        for entry in std::fs::read_dir(place(folders)).into_iter().flatten().flatten() {
            let file = entry.path();
            let Some(id) = file.file_stem().map(|s| s.to_string_lossy().into_owned()).filter(|_| file.extension().is_some_and(|e| e == "json")) else { continue };
            let Some(note) = read(folders, &id).filter(|n| n.session != self.session.name()) else { continue };
            if note.dismissed {
                // Its program may still go on with it. After that, only the copy of unsaved work stays.
                if !Autosave::new(copies(folders), 1).is_running(&note.session) {
                    forget(folders, &id);
                }
                continue;
            }
            let copy = match source(folders, &note) {
                Ok(Source::Copy(copy)) => Some(copy),
                Ok(Source::Saved(_)) => None,
                Err(true) => continue,
                Err(false) => {
                    forget(folders, &id);
                    continue;
                }
            };
            let here = open.as_deref().zip(note.path.as_deref()).is_some_and(|(a, b)| same_file(a, b));
            if here && copy.is_none() {
                // The person has this very film open already.
                forget(folders, &id);
                continue;
            }
            let Note { who, proven, colour, film, path, made, time, seconds, clips, media, .. } = note;
            let text = match (here, made) {
                (true, _) => format!("{who} changed '{film}' while the window was closed. You have it open without these changes. Open the changed one?"),
                (false, true) if !film.trim().is_empty() && film != "Untitled" => format!("{who} made '{film}' while the window was closed. Open it?"),
                (false, true) => format!("{who} made a film while the window was closed. Open it?"),
                (false, false) => format!("{who} changed '{film}' while the window was closed. Open it?"),
            };
            found.push(FilmOffer { id, who, proven, colour, film, path, unsaved: copy.is_some(), copy, made, open_here: here, time, seconds, clips, media, text });
        }
        found.sort_by(|a, b| b.time.cmp(&a.time).then(a.id.cmp(&b.id)));
        found
    }

    /// Opens an offered film in place of the open one and takes it off the list. Ask about unsaved changes of the open film
    /// first. With `seen`, only when the open film is still the one that was seen, unchanged.
    pub fn open_film_offer(&self, id: &str, seen: Option<Seen>) -> Result<(), String> {
        let folders = self.session.folders().clone();
        let gone = || "This film is not there any more.".to_owned();
        let note = read(&folders, id).ok_or_else(gone)?;
        match source(&folders, &note) {
            Ok(Source::Copy(copy)) => self.session.recover_at(&copy, seen).map_err(|e| e.to_string())?,
            Ok(Source::Saved(file)) => self.session.open_at(&file, seen).map_err(|e| e.to_string())?,
            Err(_) => return Err(gone()),
        }
        forget(&folders, id);
        Ok(())
    }

    /// Takes a film off the list without opening it. Its file stays where it is, and work that was not saved stays among
    /// the unsaved work of the start page.
    pub fn dismiss_film_offer(&self, id: &str) {
        let folders = self.session.folders();
        if let Some(note) = read(folders, id) {
            store(folders, id, &Note { dismissed: true, ..note });
        }
    }

    /// Calls `f` with the list whenever it changes, first when there is something in it. On a thread of its own, until the
    /// app ends.
    pub fn on_film_offers(self: &Arc<Self>, f: impl Fn(Vec<FilmOffer>) + Send + 'static) {
        let app = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("offers".into()).spawn(move || {
            let mut last = vec![];
            while let Some(app) = app.upgrade() {
                let now = app.film_offers();
                drop(app);
                if now != last {
                    f(now.clone());
                    last = now;
                }
                std::thread::sleep(LOOK);
            }
        });
    }

    /// What an agent has to know when no window shows its work. None in a window.
    pub(crate) fn no_window(&self) -> Option<String> {
        if self.interactive {
            return None;
        }
        let kept = if self.alone.load(Ordering::Relaxed) {
            "It is kept, and offered to the person when they open the window. From then on you work in the film that is open there."
        } else {
            "It is only in this program until you save it with project_save."
        };
        let window = if vv_engine::windows(self.session.folders()).is_empty() { "No window of V-O-U-Y VIDEO is open." } else { "A window of V-O-U-Y VIDEO is open, but this program does not work in it." };
        Some(format!("{window} What you make is a film of your own, which the person does not see. {kept}"))
    }
}

/// Whether a call of this tool changes nothing, for callers that have no app at hand.
pub fn only_reads(tool: &str, arguments: &Value) -> bool {
    match tool {
        "tool_run" => arguments["name"].as_str().is_some_and(|name| name != "tool_run" && only_reads(name, &arguments["arguments"])),
        _ => tools::all().iter().any(|t| t.name == tool && t.kind == Kind::Read),
    }
}

/// Writes down what an agent makes in an app without a window.
pub struct Keeper {
    app: Arc<App>,
    /// The film that is open now, as it was last written down.
    film: Arc<Mutex<Film>>,
    _follow: Subscription,
}

#[derive(Default)]
struct Film {
    id: String,
    /// Changed since it was opened. What is not saved then is the agent's work.
    touched: bool,
    saved: bool,
    made: bool,
    /// The agent works somewhere else.
    left: bool,
    state: Option<(u64, bool)>,
    note: Option<Note>,
}

impl Keeper {
    pub fn new(app: &Arc<App>) -> Keeper {
        app.alone.store(true, Ordering::Relaxed);
        let film = Arc::new(Mutex::new(Film { id: id_of(app), made: true, ..Film::default() }));
        let (weak, kept) = (Arc::downgrade(app), film.clone());
        let follow = app.session.subscribe(move |e| match e {
            // Events come after the act and from any thread, so one of the film before can come after `Opened`. An edit counts
            // only when there is unsaved work, and a save only when it is the file of this film.
            Event::Project { .. } => kept.lock().touched = true,
            Event::Saved { path } => {
                let Some(app) = weak.upgrade() else { return };
                {
                    let mut film = kept.lock();
                    film.saved |= app.session.path().as_ref() == Some(path);
                }
                write(&weak, &kept);
            }
            Event::Opened => {
                let Some(app) = weak.upgrade() else { return };
                let mut film = kept.lock();
                let id = id_of(&app);
                if film.id == id {
                    // Two films were opened at once, and the other event came first.
                    return;
                }
                let before = std::mem::replace(&mut *film, Film { id, made: app.session.path().is_none(), ..Film::default() });
                // A film that was saved before another one took its place is offered too. Unsaved work was thrown away.
                match before.note.filter(|n| !n.unsaved) {
                    Some(note) => store(app.session.folders(), &before.id, &Note { ready: true, ..note }),
                    None => forget(app.session.folders(), &before.id),
                }
            }
            _ => {}
        });
        Keeper { app: app.clone(), film, _follow: follow }
    }

    pub fn app(&self) -> &Arc<App> {
        &self.app
    }

    /// Writes down how far the film is, for the case that this program is killed. Cheap when nothing changed.
    pub fn note(&self) {
        write(&Arc::downgrade(&self.app), &self.film);
    }

    /// The agent works somewhere else from now on. Keeps what is not saved and offers the film. The answer names the offer.
    /// None when there is nothing to offer.
    pub fn leave(&self) -> Option<String> {
        if let Err(e) = self.app.session.keep_unsaved() {
            eprintln!("Unsaved work could not be kept: {e}");
        }
        // A film that comes in right now is the one to offer, as soon as its event is here.
        for _ in 0..100 {
            if self.film.lock().id == id_of(&self.app) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        self.film.lock().left = true;
        self.note();
        let film = self.film.lock();
        film.note.is_some().then(|| film.id.clone())
    }

    /// The person opened the film, so that it is theirs now.
    fn taken(&self) -> bool {
        let film = self.film.lock();
        film.left && film.note.is_some() && read(self.app.session.folders(), &film.id).is_none()
    }

    /// The agent comes back to its film. False when the person has taken it.
    pub fn back(&self) -> bool {
        if self.taken() {
            return false;
        }
        self.film.lock().left = false;
        self.note();
        true
    }

    /// Goes on with a film that another program or an earlier run offered and that nobody took. False when it is gone.
    pub fn resume(&self, id: &str) -> bool {
        let Some(note) = read(self.app.session.folders(), id) else { return false };
        if self.app.open_film_offer(id, None).is_err() {
            return false;
        }
        let mut film = self.film.lock();
        (film.touched, film.saved) = (true, true);
        film.made = note.made;
        true
    }

    /// Nobody works on the film here any more. When the person has taken it, the copies of unsaved work go. Otherwise it is
    /// offered as it is now, also when it changed after the person took it.
    pub fn end(&self) {
        let changed = self.film.lock().state != Some((self.app.session.revision(), self.app.session.is_dirty()));
        if !self.taken() || changed {
            self.leave();
            return;
        }
        let folders = self.app.session.folders();
        if let Some(copy) = copy_of(folders, self.app.session.name()) {
            self.app.session.discard(&copy);
        }
    }
}

fn id_of(app: &App) -> String {
    format!("{}-{}", app.session.name(), app.session.project_id())
}

fn store(folders: &Folders, id: &str, note: &Note) {
    if let Some(file) = note_file(folders, id)
        && let Ok(data) = serde_json::to_vec_pretty(note)
    {
        let _ = std::fs::create_dir_all(place(folders));
        let _ = vv_core::persist::write_atomic(&file, &data);
    }
}

fn write(app: &Weak<App>, film: &Mutex<Film>) {
    let Some(app) = app.upgrade() else { return };
    let mut film = film.lock();
    let s = &app.session;
    // Another film came in, and `Opened` is on its way. What is read now is not about the one that this note is for.
    if film.id != id_of(&app) {
        return;
    }
    let state = (s.revision(), s.is_dirty());
    let ready = film.left;
    if !(film.saved || film.touched && state.1) || (film.state == Some(state) && film.note.as_ref().is_some_and(|n| n.ready == ready)) {
        return;
    }
    let p = s.project();
    if p.sequences.iter().flat_map(|s| &s.tracks).all(|t| t.clips.is_empty()) && p.media.is_empty() && s.path().is_none() {
        return;
    }
    let control = s.control_view();
    let agent = control.known.iter().find(|a| a.connected && a.name != vv_core::control::ASSISTANT);
    // An agent that has left by now is still the one whose work this is.
    let (who, proven, colour) = match (agent, &film.note) {
        (Some(a), _) => (a.name.clone(), a.proven, a.colour),
        (None, Some(n)) => (n.who.clone(), n.proven, n.colour),
        (None, None) => ("An agent".into(), false, 1),
    };
    let note = Note {
        who,
        proven,
        colour,
        film: p.name.clone(),
        path: s.path(),
        unsaved: state.1,
        made: film.made,
        time: SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()),
        seconds: longest(&p).map_or(0.0, |s| s.1),
        clips: longest(&p).map_or(0, |s| clips_seen(s.0)),
        media: p.media.len(),
        session: s.name().into(),
        ready,
        dismissed: false,
    };
    if film.id != id_of(&app) {
        return;
    }
    store(s.folders(), &film.id, &note);
    film.state = Some(state);
    film.note = Some(note);
}

#[cfg(test)]
mod tests {
    use super::*;
    use vv_core::edit::NewClip;
    use vv_core::{Command, Content, Placement};
    use vv_engine::NewProject;

    fn start(dir: &Path, window: bool) -> Arc<App> {
        // SAFETY: every test of this program sets the same value.
        unsafe { std::env::set_var("VOUY_VIDEO_NO_SOUND", "1") };
        App::start(Folders::inside(&dir.join("home")), window).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vv-alone-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn add_clip(app: &App, who: &str) {
        let p = app.session.project();
        let clip = NewClip { duration: Some(48), ..NewClip::new(Content::Generator { kind: "solid".into() }, p.active().duration()) };
        let track = p.active().tracks.iter().find(|t| t.kind == TrackKind::Video).unwrap().id;
        app.session.apply(who, Command::AddClip { track, clip: Box::new(clip), placement: Placement::Overwrite }).unwrap();
    }

    /// Drops a hidden copy and waits until its threads have let go of it.
    fn end(parts: (Keeper, Arc<App>), window: &App, id: &str) {
        let session = parts.1.session.name().to_owned();
        assert!(id.starts_with(&session));
        drop(parts);
        let began = std::time::Instant::now();
        while Autosave::new(copies(window.session.folders()), 1).is_running(&session) {
            assert!(began.elapsed() < Duration::from_secs(10), "the copy does not end");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_film_made_alone_is_offered_and_opened() {
        let dir = folder("offer");
        let hidden = start(&dir, false);
        let keeper = Keeper::new(&hidden);
        hidden.session.admit("Claude Code", Some("agent:1"));
        assert_eq!(keeper.leave(), None, "an empty film is not offered");
        hidden.session.create(NewProject { name: "Harbour".into(), settings: Default::default() });
        add_clip(&hidden, "Claude Code");
        keeper.note();
        let window = start(&dir, true);
        window.session.create(NewProject { name: "Mine".into(), settings: Default::default() });
        assert!(window.film_offers().is_empty(), "it is still being worked on");
        let id = keeper.leave().unwrap();
        let offers = window.film_offers();
        assert_eq!(offers.len(), 1);
        let o = &offers[0];
        assert_eq!((o.id.as_str(), o.who.as_str(), o.proven, o.film.as_str(), o.clips), (id.as_str(), "Claude Code", true, "Harbour", 1));
        assert!(o.made && o.unsaved && !o.open_here && o.seconds > 1.0);
        assert_eq!(o.text, "Claude Code made 'Harbour' while the window was closed. Open it?");
        assert_eq!(window.session.project().name, "Mine", "nothing is opened by itself");
        let stale = window.session.seen();
        window.session.apply("user", Command::RenameProject { name: "Mine now".into() }).unwrap();
        assert!(window.open_film_offer(&id, Some(stale)).is_err());
        assert_eq!(window.film_offers().len(), 1, "a refused one stays on the list");
        window.open_film_offer(&id, None).unwrap();
        assert_eq!((window.session.project().name.as_str(), window.session.is_dirty()), ("Harbour", true));
        assert!(window.film_offers().is_empty());
        assert!(window.open_film_offer(&id, None).unwrap_err().contains("not there"));
        // The hidden copy ends later and leaves nothing behind that would come up as lost work.
        assert!(!keeper.back(), "it is the person's film now");
        keeper.end();
        end((keeper, hidden), &window, &id);
        assert!(window.session.leftovers().is_empty() && window.film_offers().is_empty());
        assert!(window.open_film_offer("../config/agent", None).is_err());
        drop(window);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_saved_film_is_offered_as_its_file_and_not_when_it_is_open() {
        let dir = folder("saved");
        let film = dir.join("harbour.vvproj");
        let hidden = start(&dir, false);
        let keeper = Keeper::new(&hidden);
        hidden.session.create(NewProject { name: "Harbour".into(), settings: Default::default() });
        add_clip(&hidden, "Claude");
        hidden.session.save(Some(&film)).unwrap();
        // Another film takes its place. The first one is still worth telling of.
        hidden.session.create(NewProject { name: "Second".into(), settings: Default::default() });
        assert_eq!(keeper.leave(), None);
        let window = start(&dir, true);
        let offers = window.film_offers();
        assert_eq!((offers.len(), offers[0].unsaved, offers[0].path.as_deref()), (1, false, Some(&*film)));
        window.session.open(&film).unwrap();
        assert!(window.film_offers().is_empty(), "the person has it open");

        // Changes that were not saved are another version, and are offered as that.
        hidden.session.open(&film).unwrap();
        add_clip(&hidden, "Claude");
        let id = keeper.leave().unwrap();
        let offers = window.film_offers();
        assert!(offers.len() == 1 && offers[0].open_here && !offers[0].made && offers[0].text.contains("without these changes"), "{offers:?}");
        window.dismiss_film_offer(&id);
        assert!(window.film_offers().is_empty());
        keeper.end();
        assert!(window.film_offers().is_empty(), "no is no");
        end((keeper, hidden), &window, &id);
        assert!(window.film_offers().is_empty());
        assert_eq!(window.session.leftovers().len(), 1, "work that was not saved is not lost by a no");
        drop(window);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_film_can_be_gone_on_with() {
        let dir = folder("resume");
        let first = start(&dir, false);
        let keeper = Keeper::new(&first);
        add_clip(&first, "Claude");
        let id = keeper.leave().unwrap();
        drop((keeper, first));
        let again = start(&dir, false);
        let keeper = Keeper::new(&again);
        assert!(keeper.resume(&id));
        assert_eq!(again.session.project().active().duration(), 48);
        assert!(!keeper.resume(&id), "only once");
        assert!(keeper.leave().is_some(), "it is offered again when the agent leaves again");
        assert!(again.no_window().unwrap().contains("No window"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn clips_are_counted_as_a_person_sees_them() {
        let dir = folder("count");
        let app = start(&dir, false);
        let s = &app.session;
        let info = vv_core::MediaInfo { duration: 60.0, width: 1920, height: 1080, has_video: true, has_audio: true, sample_rate: 48000, channels: 2, ..Default::default() };
        let item = serde_json::json!({ "id": 0, "name": "a.mp4", "path": "/media/a.mp4", "kind": "video", "info": info });
        let media = s.apply("user", Command::AddMedia { item: serde_json::from_value(item).unwrap() }).unwrap().first();
        let place = Command::AddMediaClip { media, video_track: None, audio_track: None, start: 0, src_in: 0.0, src_out: Some(4.0), placement: Placement::Overwrite };
        let made = s.apply("user", place).unwrap().created;
        let mut p = (*s.project()).clone();
        // A title of three layers, each on a track of its own.
        let q = Arc::make_mut(&mut p.sequences[0]);
        for n in 0..3 {
            let mut c = vv_core::Clip::new(900 + n, "layer", Content::Generator { kind: "title".into() }, 0, 48);
            (c.group, c.made) = (Some(990), Some(Arc::default()));
            q.tracks.push(Arc::new(vv_core::Track { clips: vec![Arc::new(c)], ..vv_core::Track::new(910 + n, TrackKind::Video, "T") }));
        }
        let mut c = vv_core::Clip::new(950, "line", Content::Caption { words: vec![] }, 0, 48);
        c.group = None;
        q.tracks.push(Arc::new(vv_core::Track { clips: vec![Arc::new(c)], ..vv_core::Track::new(951, TrackKind::Caption, "C") }));
        assert_eq!((made.len(), p.sequences[0].tracks.iter().map(|t| t.clips.len()).sum::<usize>()), (2, 6));
        assert_eq!(clips_seen(longest(&p).unwrap().0), 2, "one shot with its sound, and one title");
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Edits, saves, other films and the writer of notes come from threads of their own, at moments that chance picks.
    /// It ends, no note is about another film than the one it is named after, and a film that was only looked at is not
    /// offered.
    #[test]
    fn notes_are_about_their_own_film_whenever_it_changes() {
        use std::collections::{HashMap, HashSet};
        use std::sync::atomic::AtomicBool;
        fn chance(seed: &mut u64) -> u64 {
            (*seed ^= *seed << 13, *seed ^= *seed >> 7, *seed ^= *seed << 17);
            *seed
        }
        let dir = folder("race");
        let app = start(&dir, false);
        let keeper = Arc::new(Keeper::new(&app));
        let s = app.session.clone();
        s.set_auto_analyse(false);
        // What each film is called, and which ones were changed.
        let films: Arc<Mutex<HashMap<String, String>>> = Arc::new(Mutex::new([(id_of(&app), "Untitled".into())].into()));
        let changed: Arc<Mutex<HashSet<String>>> = Arc::default();
        let (over, edits) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(true)));
        let mut threads = vec![];
        for n in 0..2u64 {
            let (app, over, edits, changed) = (app.clone(), over.clone(), edits.clone(), changed.clone());
            threads.push(std::thread::spawn(move || {
                let mut seed = 77 + n;
                while !over.load(Ordering::SeqCst) {
                    if edits.load(Ordering::SeqCst) {
                        let from = app.session.project_id();
                        let _ = app.session.apply("Claude", Command::SetNotes { notes: chance(&mut seed).to_string() });
                        // Several films may have come and gone meanwhile.
                        changed.lock().extend((from..=app.session.project_id()).map(|n| format!("{}-{n}", app.session.name())));
                    }
                    std::thread::sleep(Duration::from_micros(chance(&mut seed) % 900));
                }
            }));
        }
        for n in 0..2u64 {
            let (keeper, over) = (keeper.clone(), over.clone());
            threads.push(std::thread::spawn(move || {
                let mut seed = 7 + n;
                while !over.load(Ordering::SeqCst) {
                    match chance(&mut seed) % 8 {
                        0 => drop(keeper.leave()),
                        1 => drop(keeper.back()),
                        _ => keeper.note(),
                    }
                    std::thread::sleep(Duration::from_micros(chance(&mut seed) % 300));
                }
            }));
        }
        let (tell, done) = std::sync::mpsc::channel();
        let (home, files) = (dir.clone(), films.clone());
        let worker = std::thread::spawn({
            let (app, changed, edits) = (app.clone(), changed.clone(), edits.clone());
            move || {
                let (s, mut seed) = (app.session.clone(), 4711u64);
                let paths: Vec<PathBuf> = (0..4).map(|n| home.join(format!("film{n}.vvproj"))).collect();
                for (n, path) in paths.iter().enumerate() {
                    s.create(NewProject { name: format!("film{n}"), settings: Default::default() });
                    files.lock().insert(id_of(&app), format!("film{n}"));
                    s.save(Some(path)).unwrap();
                    changed.lock().insert(id_of(&app));
                }
                let (mut wrong, mut told) = (vec![], HashSet::new());
                for round in 0..300 {
                    let n = chance(&mut seed) as usize % 6;
                    edits.store(!n.is_multiple_of(3), Ordering::SeqCst);
                    if n < 4 {
                        s.open(&paths[n]).unwrap();
                    } else {
                        s.create(NewProject { name: format!("new{round}"), settings: Default::default() });
                    }
                    files.lock().insert(id_of(&app), if n < 4 { format!("film{n}") } else { format!("new{round}") });
                    std::thread::sleep(Duration::from_micros(chance(&mut seed) % 4000));
                    if n < 3 && edits.load(Ordering::SeqCst) {
                        // A save is work on a film too.
                        changed.lock().insert(id_of(&app));
                        let _ = s.save(None);
                    }
                    // Every note that stands there now.
                    for f in std::fs::read_dir(place(s.folders())).into_iter().flatten().flatten().map(|e| e.path()) {
                        let id = f.file_stem().unwrap().to_string_lossy().into_owned();
                        let Some(note) = read(s.folders(), &id) else { continue };
                        let name = files.lock().get(&id).cloned().unwrap_or_default();
                        if note.film != name {
                            wrong.push(format!("round {round}: the note of '{name}' is about '{}'", note.film));
                        }
                        told.insert(id);
                    }
                }
                tell.send((wrong, told)).unwrap();
            }
        });
        let (mut wrong, told) = done.recv_timeout(Duration::from_secs(240)).expect("two threads wait for each other");
        over.store(true, Ordering::SeqCst);
        threads.into_iter().chain([worker]).for_each(|t| t.join().unwrap());
        wrong.extend(told.difference(&changed.lock()).map(|id| format!("'{}' was only looked at", films.lock()[id])));
        assert!(wrong.is_empty() && told.len() > 20, "{} wrong notes, such as {:?}", wrong.len(), &wrong[..wrong.len().min(4)]);
        drop((keeper, app, s));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reading_and_changing_are_told_apart() {
        let none = Value::Null;
        assert!(only_reads("project_state", &none) && only_reads("timeline_get", &none));
        assert!(!only_reads("clip_add", &none) && !only_reads("batch", &none) && !only_reads("no_such_tool", &none));
        let run = |name: &str| only_reads("tool_run", &serde_json::json!({ "name": name }));
        assert!(run("project_state") && !run("clip_add") && !run("tool_run"));
    }
}
