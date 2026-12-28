//! A short text that teaches Vouy how to work well in this app. It is a skill
//! in the folder that Vouy has for them, and only there when the person wants it.

use core_model::{brand, fsx};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const FILE: &str = "SKILL.md";
const VERSION: &str = "1";
const TEXT: &str = include_str!("../../assets/vouy-guide.md");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Missing,
    Here,
    /// From an earlier version of this app.
    Old,
    /// A folder with this name that this app did not make.
    Foreign,
}

/// Not the name of the MCP server, because Vouy could not tell the two apart.
fn name() -> String {
    format!("{}-guide", brand::SLUG)
}

fn folder(skills: &Path) -> PathBuf {
    skills.join(name())
}

/// Says that this app made the folder, and which text is in it.
fn mark(folder: &Path) -> PathBuf {
    folder.join(format!(".{}", brand::SLUG))
}

pub fn state(skills: &Path) -> State {
    let folder = folder(skills);
    let Ok(about) = fs::symlink_metadata(&folder) else { return State::Missing };
    let mark = fs::read_to_string(mark(&folder)).ok().filter(|_| about.is_dir());
    match mark.as_deref().map(str::trim) {
        None => State::Foreign,
        Some(VERSION) if folder.join(FILE).is_file() => State::Here,
        Some(_) => State::Old,
    }
}

pub fn install(skills: &Path) -> Result<(), String> {
    if state(skills) == State::Foreign {
        return Err(format!(
            "Vouy already has a skill named {} that came from somewhere else, so it was left alone.",
            name()
        ));
    }
    let folder = folder(skills);
    let write = |path: &Path, text: &str| fsx::write_atomic(path, text.as_bytes());
    let written = write(&mark(&folder), VERSION).and_then(|()| write(&folder.join(FILE), &brand::named(TEXT)));
    written.map_err(|e| format!("The guide could not be saved: {e}."))
}

/// Removes only what `install` wrote.
pub fn remove(skills: &Path) -> Result<(), String> {
    if !matches!(state(skills), State::Here | State::Old) {
        return Ok(());
    }
    let folder = folder(skills);
    for path in [folder.join(FILE), mark(&folder)] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(format!("The guide for Vouy could not be removed: {error}."));
            }
            _ => {}
        }
    }
    // Something else in it belongs to the person.
    let _ = fs::remove_dir(&folder);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_model::fsx::scratch;

    #[test]
    fn the_guide_comes_and_goes_without_a_trace() {
        let skills = scratch("guide").join("skills");
        assert_eq!(state(&skills), State::Missing);
        install(&skills).unwrap();
        assert_eq!(state(&skills), State::Here);
        let text = fs::read_to_string(skills.join("aevora-guide/SKILL.md")).unwrap();
        let head: Vec<&str> = text.lines().take(4).collect();
        assert_eq!((head[0], head[1], head[3]), ("---", "name: aevora-guide", "---"));
        assert!(head[2].starts_with("description: ") && head[2].len() < 1024);
        assert!(text.contains("Aevora is the person's own workspace.") && !text.contains(['{', '}']));
        fs::write(skills.join("aevora-guide/.aevora"), "0").unwrap();
        assert_eq!(state(&skills), State::Old);
        install(&skills).unwrap();
        assert_eq!(state(&skills), State::Here);
        remove(&skills).unwrap();
        assert_eq!(state(&skills), State::Missing);
        assert!(!skills.join("aevora-guide").exists());
        remove(&skills).unwrap();
    }

    #[test]
    fn a_skill_of_the_person_is_never_touched() {
        let skills = scratch("guide-foreign");
        let own = skills.join("aevora-guide/SKILL.md");
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        fs::write(&own, "mine").unwrap();
        assert_eq!(state(&skills), State::Foreign);
        assert!(install(&skills).unwrap_err().contains("left alone"));
        remove(&skills).unwrap();
        assert_eq!(fs::read_to_string(&own).unwrap(), "mine");
        fs::remove_file(&own).unwrap();
        fs::remove_dir(own.parent().unwrap()).unwrap();
        install(&skills).unwrap();
        fs::write(skills.join("aevora-guide/notes.md"), "mine").unwrap();
        remove(&skills).unwrap();
        assert!(skills.join("aevora-guide/notes.md").is_file() && !own.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_another_folder_is_left_alone() {
        let (skills, other) = (scratch("guide-link"), scratch("guide-link-target"));
        fs::write(other.join(".aevora"), "1").unwrap();
        fs::write(other.join("SKILL.md"), "mine").unwrap();
        std::os::unix::fs::symlink(&other, skills.join("aevora-guide")).unwrap();
        assert_eq!(state(&skills), State::Foreign);
        assert!(install(&skills).is_err());
        remove(&skills).unwrap();
        assert_eq!(fs::read_to_string(other.join("SKILL.md")).unwrap(), "mine");
    }
}
