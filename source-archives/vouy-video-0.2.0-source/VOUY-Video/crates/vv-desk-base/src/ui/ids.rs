//! A check for controls that share an id.
//!
//! Two elements with the same id in the same place share their click state, and the one that is drawn later never
//! gets its clicks. Debug builds look at every control that is drawn and write one line to the error output for each
//! id that is used twice. The built program does none of this.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use gpui::{IntoElement, Styled, canvas};

/// The controls of one frame, by the path of their ids from the window down.
#[derive(Default)]
pub struct Seen {
    now: HashMap<String, u32>,
    told: HashSet<String>,
}

impl Seen {
    /// A new frame begins, and every id may be used once again.
    pub fn begin(&mut self) {
        self.now.clear();
    }

    /// Notes a control that is drawn. Returns its path the first time it is the second one there.
    pub fn claim(&mut self, path: String) -> Option<String> {
        let n = self.now.entry(path.clone()).or_default();
        *n += 1;
        (*n > 1 && self.told.insert(path.clone())).then_some(path)
    }

    /// Every path that was used twice in one frame so far.
    pub fn clashes(&self) -> Vec<String> {
        let mut all: Vec<String> = self.told.iter().cloned().collect();
        all.sort();
        all
    }
}

thread_local! {
    static SEEN: RefCell<Seen> = RefCell::default();
}

/// The ids that were used twice since the app started.
pub fn clashes() -> Vec<String> {
    SEEN.with(|s| s.borrow().clashes())
}

/// Put this first into the root of the window: it starts the count of every frame.
pub fn frame() -> Option<impl IntoElement> {
    cfg!(debug_assertions).then(|| canvas(|_, _, _| {}, |_, _, _, _| SEEN.with(|s| s.borrow_mut().begin())).absolute().size_0())
}

/// Put this into a control that has an id and takes clicks. It is drawn with the control, so a row that is only
/// measured does not count.
pub fn watch() -> Option<impl IntoElement> {
    cfg!(debug_assertions).then(|| {
        canvas(
            |_, _, _| {},
            |_, _, window, _| {
                let path = window.with_global_id("id".into(), |id, _| id.to_string());
                if let Some(path) = SEEN.with(|s| s.borrow_mut().claim(path)) {
                    eprintln!("Two controls share the id {}. Only one of them gets its clicks.", path.trim_end_matches(".id"));
                }
            },
        )
        .absolute()
        .size_0()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_used_twice_in_one_frame_is_reported_once() {
        let mut s = Seen::default();
        assert_eq!(s.claim("browser.import".into()), None);
        assert_eq!(s.claim("browser.look".into()), None);
        assert_eq!(s.claim("browser.import".into()), Some("browser.import".into()));
        assert_eq!(s.claim("browser.import".into()), None, "told once");
        s.begin();
        assert_eq!(s.claim("browser.import".into()), None, "the next frame may use it again");
        assert_eq!(s.claim("browser.import".into()), None, "and the clash is already known");
        assert_eq!(s.clashes(), ["browser.import"]);
    }

    #[test]
    fn the_same_id_in_two_places_is_fine() {
        let mut s = Seen::default();
        assert_eq!(s.claim("browser.import".into()), None);
        assert_eq!(s.claim("monitor.import".into()), None);
        assert!(s.clashes().is_empty());
    }

    /// The ids that `button("..")` and `icon_button("..")` get in one source file.
    fn button_ids(source: &str) -> Vec<String> {
        let mut ids = vec![];
        for start in ["button(\"", "icon_button(\""] {
            let mut rest = source;
            while let Some(at) = rest.find(start) {
                let named = rest[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
                rest = &rest[at + start.len()..];
                if let Some(end) = rest.find('"').filter(|_| !named) {
                    ids.push(rest[..end].to_string());
                }
            }
        }
        ids
    }

    fn sources(folder: &std::path::Path, into: &mut Vec<std::path::PathBuf>) {
        for f in std::fs::read_dir(folder).unwrap().flatten() {
            let path = f.path();
            if path.is_dir() {
                sources(&path, into);
            } else if path.extension().is_some_and(|e| e == "rs") {
                into.push(path);
            }
        }
    }

    #[test]
    fn button_ids_are_read_from_source() {
        let ids = button_ids(r#"h().child(icon_button("import", "plus")).child(button("go", "Go")).child(command_button("x", cx))"#);
        assert_eq!(ids, ["go", "import"]);
    }

    /// The fault this guards against: a large and a small button for the same thing in one panel, both called "import".
    /// Give each button of a file its own name, also when only one of them shows at a time.
    #[test]
    fn no_file_names_two_buttons_alike() {
        // Every crate of the window stands beside this one.
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = vec![];
        for c in std::fs::read_dir(crates).unwrap().flatten().filter(|c| c.file_name().to_string_lossy().starts_with("vv-desk")) {
            sources(&c.path().join("src"), &mut files);
        }
        assert!(files.len() > 100, "the sources are found");
        let mut twice = vec![];
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            let mut ids = button_ids(code);
            ids.sort();
            for pair in ids.windows(2) {
                if pair[0] == pair[1] {
                    twice.push(format!("{}: \"{}\"", file.strip_prefix(crates).unwrap().display(), pair[0]));
                }
            }
        }
        twice.dedup();
        assert!(twice.is_empty(), "two buttons with one id:\n{}", twice.join("\n"));
    }
}
