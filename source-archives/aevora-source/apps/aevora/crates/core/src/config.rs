use crate::{brand, fsx};
use jiff::civil::Weekday;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Settings of this computer. The workspace holds everything else.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub workspace: Option<PathBuf>,
    pub theme: ThemeChoice,
    /// Uses the window frame of the system in place of the app's own.
    pub system_frame: bool,
    pub reduce_motion: bool,
    pub zoom: f32,
    pub sunday_first: bool,
    pub twelve_hour: bool,
    pub day_starts: u8,
    pub day_ends: u8,
    /// Another time zone to show beside the hours of the calendar.
    pub second_zone: Option<String>,
    /// Minutes of work after which the timer speaks of a rest.
    pub rest_after: Option<u32>,
    pub show_tabs: bool,
    pub row_height: RowHeight,
    pub text_wide: bool,
    /// How long versions of pages are kept.
    pub history_days: u32,
    pub sidebar_open: bool,
    pub sidebar_width: f32,
    pub canvas_grid: bool,
    pub canvas_snap: bool,
    pub default_reminder: Option<u32>,
    /// Shows reminders outside the window too.
    pub system_notifications: bool,
    pub agents_enabled: bool,
    pub welcomed: bool,
    pub window: Option<[f32; 2]>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RowHeight {
    Compact,
    #[default]
    Normal,
    Roomy,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            workspace: None,
            theme: ThemeChoice::System,
            system_frame: !cfg!(target_os = "linux"),
            reduce_motion: false,
            zoom: 1.0,
            sunday_first: false,
            twelve_hour: false,
            day_starts: 8,
            day_ends: 18,
            second_zone: None,
            rest_after: Some(25),
            show_tabs: true,
            row_height: RowHeight::Normal,
            text_wide: false,
            history_days: crate::history::KEEP_DAYS,
            sidebar_open: true,
            sidebar_width: 240.0,
            canvas_grid: true,
            canvas_snap: true,
            default_reminder: Some(10),
            system_notifications: true,
            agents_enabled: false,
            welcomed: false,
            window: None,
            extra: Map::new(),
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Self {
        let bytes = std::fs::read(path).unwrap_or_default();
        let mut config = serde_json::from_slice(&bytes).unwrap_or_else(|_| Self::from_good_fields(&bytes));
        config.zoom = if config.zoom.is_finite() { config.zoom.clamp(0.7, 2.0) } else { 1.0 };
        config.sidebar_width =
            if config.sidebar_width.is_finite() { config.sidebar_width.clamp(200.0, 360.0) } else { 240.0 };
        config.day_starts = config.day_starts.min(12);
        config.day_ends = config.day_ends.clamp(config.day_starts + 1, 24);
        config.history_days = config.history_days.max(1);
        config
    }

    /// One value that cannot be read, such as a theme of a newer version, is no
    /// reason to forget which folder is the workspace.
    fn from_good_fields(bytes: &[u8]) -> Self {
        let mut fields: Map<String, Value> = serde_json::from_slice(bytes).unwrap_or_default();
        fields.retain(|name, value| {
            let one = Map::from_iter([(name.clone(), value.clone())]);
            serde_json::from_value::<Self>(Value::Object(one)).is_ok()
        });
        serde_json::from_value(Value::Object(fields)).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self)?;
        bytes.push(b'\n');
        fsx::write_atomic(path, &bytes)
    }

    pub fn first_weekday(&self) -> Weekday {
        if self.sunday_first { Weekday::Sunday } else { Weekday::Monday }
    }

    pub fn workspace_dir(&self) -> PathBuf {
        brand::env("WORKSPACE").map(PathBuf::from).or_else(|| self.workspace.clone()).unwrap_or_else(default_workspace)
    }
}

pub fn home() -> PathBuf {
    let from = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    // Some shells on Windows set HOME to another place, and others not at all.
    let (first, second) = if cfg!(windows) { ("USERPROFILE", "HOME") } else { ("HOME", "USERPROFILE") };
    from(first).or_else(|| from(second)).unwrap_or_else(std::env::temp_dir)
}

/// The folder for settings. It does not follow XDG variables, because an agent
/// host may start the command line without them and both must agree.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = brand::env("CONFIG_DIR") {
        return dir.into();
    }
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support").join(brand::NAME)
    } else if cfg!(windows) {
        home().join("AppData").join("Roaming").join(brand::NAME)
    } else {
        home().join(".config").join(brand::SLUG)
    }
}

pub fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

pub fn default_workspace() -> PathBuf {
    let documents = home().join("Documents");
    if documents.is_dir() { documents.join(brand::NAME) } else { home().join(brand::NAME) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_values_fall_back() {
        let dir = fsx::scratch("config");
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"zoom": 90, "sidebar_width": 5, "theme": "light", "later": [1]}"#).unwrap();
        let config = Config::load(&path);
        assert_eq!((config.zoom, config.sidebar_width, config.theme), (2.0, 200.0, ThemeChoice::Light));
        config.save(&path).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("later"));
        std::fs::write(&path, r#"{"theme": "sepia", "workspace": "/data", "zoom": "wide", "welcomed": true}"#).unwrap();
        let config = Config::load(&path);
        assert_eq!((config.workspace, config.theme, config.zoom), (Some("/data".into()), ThemeChoice::System, 1.0));
        assert!(config.welcomed);
        assert_eq!((config.day_ends, config.rest_after, config.history_days), (18, Some(25), 90));
        assert!(config.show_tabs && !config.text_wide && config.row_height == RowHeight::Normal);
        let new = r#"{"day_starts": 9, "day_ends": 3, "row_height": "roomy", "rest_after": null, "history_days": 0}"#;
        std::fs::write(&path, new).unwrap();
        let config = Config::load(&path);
        assert_eq!((config.day_ends, config.row_height, config.rest_after), (10, RowHeight::Roomy, None));
        assert_eq!(config.history_days, 1);
        std::fs::write(&path, "{broken").unwrap();
        assert_eq!(Config::load(&path), Config::default());
    }
}
