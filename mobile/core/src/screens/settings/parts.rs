use serde::{Deserialize, Serialize};

use crate::app::Part;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Phone {
    pub language: String,
    pub start: String,
    pub tabs: String,
    pub names: bool,
    pub steps: String,
    pub voice: String,
    pub answers: String,
    pub aloud: bool,
}

impl Default for Phone {
    fn default() -> Self {
        Self {
            language: "en".into(),
            start: "home".into(),
            tabs: "all".into(),
            names: false,
            steps: "line".into(),
            voice: "reed".into(),
            answers: "instant".into(),
            aloud: false,
        }
    }
}

impl Part for Phone {
    const NAME: &'static str = "phone";
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guard {
    pub face: bool,
    pub after: u32,
    pub hide: bool,
    pub away: i64,
    #[serde(skip)]
    pub here: bool,
}

impl Default for Guard {
    fn default() -> Self {
        Self { face: false, after: 5, hide: false, away: 0, here: false }
    }
}

impl Part for Guard {
    const NAME: &'static str = "guard";
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Push {
    pub device: String,
    pub token: Option<String>,
    pub sandbox: bool,
    pub public: String,
    pub asked: bool,
    pub said: Vec<String>,
    pub tz: i64,
}

impl Part for Push {
    const NAME: &'static str = "push";
}

pub const LANGUAGES: [(&str, &str); 1] = [("en", "English")];
pub const STARTS: [(&str, &str); 3] = [("home", "Home"), ("tasks", "Tasks"), ("crew", "Crew")];
pub const TABS: [(&str, &str); 2] = [("all", "All four"), ("no-crew", "Without Crew")];
pub const STEPS: [(&str, &str); 2] = [("line", "In one line"), ("all", "Every step")];
pub const VOICES: [(&str, &str); 4] = [("reed", "Reed"), ("isla", "Isla"), ("marlow", "Marlow"), ("june", "June")];
pub const ANSWERS: [(&str, &str); 2] = [("instant", "Instant"), ("think", "Think first")];
pub const LOCKS: [(u32, &str); 5] = [(0, "Right away"), (1, "1 minute"), (5, "5 minutes"), (15, "15 minutes"), (60, "1 hour")];

pub fn name_of(all: &[(&str, &str)], id: &str) -> String {
    all.iter().find(|(i, _)| *i == id).map_or_else(|| all.first().map(|(_, n)| (*n).to_string()).unwrap_or_default(), |(_, n)| (*n).to_string())
}

pub fn lock_name(minutes: u32) -> String {
    LOCKS.iter().find(|(m, _)| *m == minutes).map_or_else(|| format!("{minutes} minutes"), |(_, n)| (*n).to_string())
}

pub fn choices(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(a, b)| ((*a).to_string(), (*b).to_string())).collect()
}
