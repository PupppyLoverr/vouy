//! What the app remembers between runs.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::file::{self, FileError};
use crate::paths;

pub const MAX_RECENT: usize = 12;
const MAX_LIBRARIES: usize = 200;
/// As long as the author of a comment may be.
const MAX_AUTHOR: usize = 100;
/// So many sections, with names of at most as many letters.
const MAX_SECTIONS: usize = 64;
const MAX_SHORTCUTS: usize = 400;
const MAX_STARRED: usize = 100;
const MAX_NAME: usize = 200;
const MAX_BYTES: u64 = 1024 * 1024;
const PANEL_WIDTHS: std::ops::RangeInclusive<f32> = 160. ..=800.;
const LEFT_WIDTH: f32 = 240.;
const RIGHT_WIDTH: f32 = 280.;
/// The chat at the side of the canvas.
pub const CHAT_WIDTHS: std::ops::RangeInclusive<f32> = 320. ..=560.;
pub const CHAT_WIDTH: f32 = 360.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// What the AI bar remembers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiPrefs {
    /// The agent and model used last, with their settings.
    pub agent: String,
    pub model: Option<String>,
    /// The name of the model, to show it before the agent was asked.
    pub label: String,
    pub level: Option<String>,
    pub options: BTreeMap<String, String>,
    pub starred: Vec<Starred>,
    /// How many agents may work on one request. 0 stands for the default.
    pub team: u8,
    /// Agents that cannot be kept to the design tools and were turned on all the same.
    pub allowed: Vec<String>,
    /// Where new designs of the bar are looked for and saved.
    pub folder: Option<PathBuf>,
    /// The chat stands at the side, not over the canvas.
    pub side: bool,
    /// How wide it is there. 0 stands for the default.
    pub width: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Starred {
    pub agent: String,
    pub model: String,
    pub label: String,
}

impl AiPrefs {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn tidy(&mut self) {
        let fits = |s: &str| !s.is_empty() && s.len() <= MAX_NAME;
        self.starred.retain(|s| fits(&s.agent) && fits(&s.model) && s.label.len() <= MAX_NAME);
        self.starred.truncate(MAX_STARRED);
        self.allowed.retain(|a| fits(a));
        self.allowed.truncate(MAX_STARRED);
        self.options.retain(|k, v| fits(k) && fits(v));
        while self.options.len() > MAX_SECTIONS {
            self.options.pop_last();
        }
        self.folder.take_if(|f| !f.is_absolute() || f.to_str().is_none());
        if self.width != 0. {
            self.width = if self.width.is_finite() { self.width.clamp(*CHAT_WIDTHS.start(), *CHAT_WIDTHS.end()) } else { 0. };
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: ThemeChoice,
    /// Files opened or saved lately, newest first.
    pub recent: Vec<PathBuf>,
    /// Where the library files are that were picked, by library id. Documents hold the id only.
    pub libraries: BTreeMap<String, PathBuf>,
    pub grid: bool,
    pub snap: bool,
    pub left_width: f32,
    pub right_width: f32,
    pub left_hidden: bool,
    pub right_hidden: bool,
    /// The small bar with actions above the selection.
    pub selection_bar: bool,
    pub rulers: bool,
    /// Keyboard shortcuts as in Figma where the two differ.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub figma_keys: bool,
    /// Shortcuts chosen by hand: the name of the command and its keys, empty for none.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, String>,
    /// The name under comments.
    pub author: String,
    /// Sections of the panels whose rows are folded away.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub folded: Vec<String>,
    /// Sections that also show their rare settings.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub detailed: Vec<String>,
    #[serde(skip_serializing_if = "AiPrefs::is_empty")]
    pub ai: AiPrefs,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            recent: Vec::new(),
            libraries: BTreeMap::new(),
            grid: false,
            snap: true,
            left_width: LEFT_WIDTH,
            right_width: RIGHT_WIDTH,
            left_hidden: false,
            right_hidden: false,
            selection_bar: true,
            rulers: false,
            figma_keys: false,
            shortcuts: BTreeMap::new(),
            author: String::new(),
            folded: Vec::new(),
            detailed: Vec::new(),
            ai: AiPrefs::default(),
        }
    }
}

impl Prefs {
    pub fn path() -> PathBuf {
        paths::config_dir().join("prefs.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn save(&self) -> Result<(), FileError> {
        self.save_to(&Self::path())
    }

    /// A file that cannot be understood is kept next to it as `<name>.bad`, and the defaults are used.
    pub fn load_from(path: &Path) -> Self {
        let Some(bytes) = read(path) else { return Self::default() };
        match serde_json::from_slice::<Self>(&bytes) {
            Ok(prefs) => prefs.tidy(),
            Err(_) => {
                let mut bad = path.as_os_str().to_owned();
                bad.push(".bad");
                // When this fails the bad file stays where it is, and the next save replaces it.
                let _ = std::fs::rename(path, bad);
                Self::default()
            }
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), FileError> {
        let bytes = serde_json::to_vec_pretty(&self.clone().tidy()).map_err(|e| FileError::Invalid(e.to_string()))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(FileError::write)?;
        }
        file::write_atomic(path, &bytes, true)
    }

    pub fn push_recent(&mut self, path: &Path) {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|p| *p != path);
        self.recent.insert(0, path);
        self.recent.truncate(MAX_RECENT);
    }

    pub fn recent_existing(&self) -> Vec<PathBuf> {
        self.recent.iter().filter(|p| p.is_file()).cloned().collect()
    }

    fn tidy(mut self) -> Self {
        // JSON cannot hold a path that is not Unicode.
        self.recent.retain(|p| p.to_str().is_some_and(|s| !s.is_empty()));
        self.recent.truncate(MAX_RECENT);
        self.libraries.retain(|id, p| !id.is_empty() && p.is_absolute() && p.to_str().is_some());
        while self.libraries.len() > MAX_LIBRARIES {
            self.libraries.pop_first();
        }
        self.left_width = width(self.left_width, LEFT_WIDTH);
        self.right_width = width(self.right_width, RIGHT_WIDTH);
        self.author = self.author.trim().chars().take(MAX_AUTHOR).collect();
        self.shortcuts.retain(|name, keys| !name.is_empty() && name.len() <= MAX_SECTIONS && keys.len() <= MAX_SECTIONS && keys.is_ascii());
        while self.shortcuts.len() > MAX_SHORTCUTS {
            self.shortcuts.pop_last();
        }
        self.ai.tidy();
        for list in [&mut self.folded, &mut self.detailed] {
            list.retain(|name| !name.is_empty() && name.len() <= MAX_SECTIONS);
            list.truncate(MAX_SECTIONS);
        }
        self
    }
}

fn width(value: f32, default: f32) -> f32 {
    if value.is_finite() { value.clamp(*PANEL_WIDTHS.start(), *PANEL_WIDTHS.end()) } else { default }
}

fn read(path: &Path) -> Option<Vec<u8>> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;

    #[test]
    fn preferences_survive_a_round_trip() {
        let dir = TempDir::new();
        let path = dir.join("a/b/prefs.json");
        let mut p = Prefs { theme: ThemeChoice::Dark, grid: true, snap: false, left_width: 300., left_hidden: true, selection_bar: false, ..Prefs::default() };
        p.push_recent(&dir.join("x.vouydesign"));
        p.libraries.insert("file-1".into(), dir.join("kit.vouydesign"));
        p.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), p);
        p.grid = false;
        p.save_to(&path).unwrap();
        assert_eq!(Prefs::load_from(&path), p);
    }

    #[test]
    fn missing_file_and_missing_fields_give_defaults() {
        let dir = TempDir::new();
        let path = dir.join("prefs.json");
        assert_eq!(Prefs::load_from(&path), Prefs::default());
        assert_eq!(Prefs::load_from(&dir.path), Prefs::default());
        std::fs::write(&path, r#"{"theme":"light","later":[1]}"#).unwrap();
        assert_eq!(Prefs::load_from(&path), Prefs { theme: ThemeChoice::Light, ..Prefs::default() });
        assert!(path.exists());
    }

    #[test]
    fn a_bad_file_is_kept() {
        let dir = TempDir::new();
        let path = dir.join("prefs.json");
        for bad in ["{\"theme\":", "", "[1]", r#"{"grid":"yes"}"#] {
            std::fs::write(&path, bad).unwrap();
            assert_eq!(Prefs::load_from(&path), Prefs::default());
            assert!(!path.exists());
            assert_eq!(std::fs::read_to_string(dir.join("prefs.json.bad")).unwrap(), bad);
        }
    }

    #[test]
    fn recent_files_are_unique_newest_first_and_capped() {
        let dir = TempDir::new();
        let mut p = Prefs::default();
        for i in 0..20 {
            p.push_recent(&dir.join(&format!("{i}")));
        }
        p.push_recent(&dir.join("15"));
        assert_eq!(p.recent.len(), MAX_RECENT);
        assert_eq!(p.recent[0], dir.join("15"));
        assert_eq!(p.recent.iter().filter(|r| **r == dir.join("15")).count(), 1);
        std::fs::write(dir.join("18"), "").unwrap();
        assert_eq!(p.recent_existing(), [dir.join("18")]);
        p.push_recent(Path::new("relative"));
        assert!(p.recent[0].is_absolute());
    }

    #[test]
    fn odd_numbers_and_paths_do_not_break_saving() {
        let dir = TempDir::new();
        let path = dir.join("prefs.json");
        let ai = AiPrefs { width: 1e9, ..Default::default() };
        let mut p = Prefs { left_width: f32::NAN, right_width: 1e9, ai, ..Prefs::default() };
        #[cfg(unix)]
        p.recent.push(PathBuf::from(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(b"/a\xff".to_vec())));
        p.recent.push(dir.join("ok"));
        p.libraries.insert("relative".into(), PathBuf::from("kit.vouydesign"));
        p.libraries.extend((0..MAX_LIBRARIES + 5).map(|i| (format!("file-{i}"), dir.join("kit"))));
        p.save_to(&path).unwrap();
        let back = Prefs::load_from(&path);
        assert_eq!((back.left_width, back.right_width), (LEFT_WIDTH, 800.));
        assert_eq!(back.recent, [dir.join("ok")]);
        assert_eq!(back.ai.width, 560.);
        assert_eq!(back.libraries.len(), MAX_LIBRARIES);
        assert!(!back.libraries.contains_key("relative"));
    }

    #[test]
    fn the_name_under_comments_is_kept_short() {
        let prefs = Prefs { author: format!("  {}  ", "ä".repeat(300)), ..Default::default() }.tidy();
        assert_eq!(prefs.author, "ä".repeat(MAX_AUTHOR));
    }

    #[test]
    fn folded_sections_are_kept_and_bounded() {
        let dir = TempDir::new();
        let path = dir.path.join("prefs.json");
        let long = "x".repeat(MAX_SECTIONS + 1);
        let prefs = Prefs { folded: vec!["Fill".into(), long, String::new()], detailed: vec!["Text".into(); MAX_SECTIONS + 5], ..Default::default() };
        prefs.save_to(&path).unwrap();
        let back = Prefs::load_from(&path);
        assert_eq!((back.folded, back.detailed.len()), (vec!["Fill".to_string()], MAX_SECTIONS));
        Prefs::default().save_to(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains("folded"));
    }
}
