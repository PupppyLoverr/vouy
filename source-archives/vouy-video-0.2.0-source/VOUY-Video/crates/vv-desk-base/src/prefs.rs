//! What the app remembers between runs: colours, shortcuts, how the frame of each film stood and the like. Projects
//! hold none of it.

use std::collections::BTreeMap;
use std::path::PathBuf;

use gpui::{App, Global};
use serde::{Deserialize, Serialize};

use crate::theme::{Appearance, ClipLook, SizeChoice};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub appearance: Appearance,
    /// A name from [`crate::keymap::PRESETS`].
    pub shortcuts: String,
    /// The user's own keys, by command.
    pub keys: BTreeMap<String, Vec<String>>,
    /// The setting "Size": which of the two sets of sizes the window uses.
    pub size: SizeChoice,
    /// How the frame stood for each film, by the file of the film.
    pub films: BTreeMap<String, FilmFrame>,
    pub snapping: bool,
    /// Picture and sound of one source are selected and moved together.
    pub linking: bool,
    /// The timeline turns the page during playback.
    pub follow: bool,
    pub thumbnails: bool,
    pub waveforms: bool,
    /// The setting "Clips": how a clip shows its kind.
    pub clips: ClipLook,
    pub safe_areas: bool,
    pub grid: bool,
    pub browser_list: bool,
    pub browser_size: f32,
    /// Seconds that a new still or title lasts.
    pub still_seconds: f64,
    /// Seconds of a new transition.
    pub transition_seconds: f64,
    pub nudge_frames: i64,
    /// Find shots, faces and beats after every import.
    pub auto_analyse: bool,
    /// Make light copies of heavy films by themselves, so that they play smoothly while editing.
    pub auto_light: bool,
    /// The sound under the playhead while a hand drags it or steps by a frame.
    pub scrub_sound: bool,
    /// Other programs on this computer may connect as agents while the app is open.
    pub agents: bool,
    /// Where file dialogs open.
    pub last_folder: Option<PathBuf>,
    /// Window place and size: x, y, width, height, and whether it filled the screen.
    pub window: Option<(f32, f32, f32, f32, bool)>,
    /// Settings of other panels, by a name each panel picks. See [`Prefs::note`].
    pub more: BTreeMap<String, serde_json::Value>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            appearance: Appearance::Dark,
            shortcuts: "vouy".into(),
            keys: BTreeMap::new(),
            size: SizeChoice::ByWindow,
            films: BTreeMap::new(),
            snapping: true,
            linking: true,
            follow: true,
            thumbnails: true,
            waveforms: true,
            clips: ClipLook::Tint,
            safe_areas: false,
            grid: false,
            browser_list: false,
            browser_size: 116.,
            still_seconds: 5.,
            transition_seconds: 1.,
            nudge_frames: 5,
            auto_analyse: false,
            auto_light: true,
            scrub_sound: true,
            agents: true,
            last_folder: None,
            window: None,
            more: BTreeMap::new(),
        }
    }
}

/// How the frame stood when a film was last open (3.2, 3.11): the height of the timeline, the open list, the open
/// groups, the pins.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilmFrame {
    pub list: String,
    pub left: bool,
    pub right: bool,
    pub pin_left: bool,
    pub pin_right: bool,
    pub tool: Option<String>,
    pub timeline: Option<f32>,
    pub groups: Option<Vec<String>>,
    /// The groups whose tracks are not drawn at the usual heights: below zero all as rows, above zero all large.
    pub heights: BTreeMap<String, i8>,
    /// When it was kept, in seconds. The oldest are forgotten first.
    pub seen: u64,
}

impl Default for FilmFrame {
    fn default() -> Self {
        Self { list: String::new(), left: true, right: true, pin_left: false, pin_right: false, tool: None, timeline: None, groups: None, heights: BTreeMap::new(), seen: 0 }
    }
}

/// The most room for light copies, in GB, is kept under this name.
pub const LIGHT_ROOM: &str = "light_room";

/// So many films keep their frame.
const FILMS: usize = 64;

struct Store {
    now: Prefs,
    file: Option<PathBuf>,
    turn: u64,
}

impl Global for Store {}

/// Reads the settings. A file that cannot be read is kept aside, so that nothing is lost, and the defaults are used.
pub fn load(file: Option<PathBuf>, cx: &mut App) {
    let now = file.as_ref().and_then(|f| std::fs::read(f).ok().map(|d| (f, d))).map(|(f, d)| {
        serde_json::from_slice(&d).unwrap_or_else(|e| {
            eprintln!("The settings in {} could not be read ({e}). The defaults are used.", f.display());
            std::fs::rename(f, f.with_extension("json.bad")).ok();
            Prefs::default()
        })
    });
    cx.set_global(Store { now: now.unwrap_or_default(), file, turn: 0 });
}

pub fn get(cx: &App) -> &Prefs {
    &cx.global::<Store>().now
}

/// Changes the settings and saves them a moment later.
pub fn set(cx: &mut App, change: impl FnOnce(&mut Prefs)) {
    let s = cx.global_mut::<Store>();
    let before = s.now.clone();
    change(&mut s.now);
    if s.now == before {
        return;
    }
    s.turn += 1;
    let turn = s.turn;
    if s.file.is_some() {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
            cx.update(|cx| {
                if cx.global::<Store>().turn == turn {
                    save(cx);
                }
            });
        })
        .detach();
    }
    cx.refresh_windows();
}

/// Writes the settings now. Runs by itself after changes, and once more when the app closes.
pub fn save(cx: &App) {
    let s = cx.global::<Store>();
    let Some(file) = &s.file else { return };
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(file.parent().unwrap_or(file))?;
        vv_core::persist::write_atomic(file, &serde_json::to_vec_pretty(&s.now)?)
    };
    if let Err(e) = write() {
        eprintln!("The settings could not be saved to {}: {e}", file.display());
    }
}

impl Prefs {
    /// Reads something a panel stored with [`Prefs::remember`].
    pub fn note<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.more.get(name).and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    /// Keeps the frame of a film, and forgets the films that were not open for the longest time.
    pub fn keep_film(&mut self, film: String, mut frame: FilmFrame) {
        frame.seen = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.films.insert(film, frame);
        while self.films.len() > FILMS {
            let Some(oldest) = self.films.iter().min_by_key(|f| f.1.seen).map(|f| f.0.clone()) else { break };
            self.films.remove(&oldest);
        }
    }

    pub fn remember(&mut self, name: &str, value: impl Serialize) {
        if let Ok(v) = serde_json::to_value(value) {
            self.more.insert(name.into(), v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_files_get_new_defaults() {
        let p: Prefs = serde_json::from_str(r#"{"appearance":"light","unknown":1}"#).unwrap();
        assert_eq!(p.appearance, Appearance::Light);
        assert!(p.snapping);
        let back: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        assert_eq!(p, back);
    }

    #[test]
    fn files_of_0_1_0_with_layouts_still_load() {
        let p: Prefs = serde_json::from_str(r#"{"workspace":"colour","layouts":{"edit":{"root":{"tabs":["media"]}}},"grid":true}"#).unwrap();
        assert!(p.grid && p.films.is_empty() && p.size == SizeChoice::ByWindow);
    }

    #[test]
    fn the_frame_of_a_film_is_kept_and_old_ones_go() {
        let mut p = Prefs::default();
        p.keep_film("a.vvproj".into(), FilmFrame { timeline: Some(300.), pin_left: true, list: "looks".into(), ..Default::default() });
        let back: Prefs = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
        let a = &back.films["a.vvproj"];
        assert_eq!((a.timeline, a.pin_left, a.list.as_str(), a.left), (Some(300.), true, "looks", true));
        for i in 0..200 {
            p.keep_film(format!("{i}.vvproj"), FilmFrame { seen: 1, ..Default::default() });
        }
        assert_eq!(p.films.len(), FILMS);
        let one: FilmFrame = serde_json::from_str(r#"{"list":"notes"}"#).unwrap();
        assert!(one.left && one.right && one.list == "notes");
    }

    #[test]
    fn panels_keep_their_own_notes() {
        let mut p = Prefs::default();
        p.remember("mixer", [1, 2]);
        assert_eq!(p.note::<[i32; 2]>("mixer"), Some([1, 2]));
        assert_eq!(p.note::<String>("mixer"), None);
    }
}
