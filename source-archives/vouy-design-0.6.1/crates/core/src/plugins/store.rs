//! The plugins that are installed, and what each may reach.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::script::{MAX_SOURCE, Program};
use crate::file;
use crate::paths;

pub const EXTENSION: &str = "vouyplugin";
const MAX_PLUGINS: usize = 100;
const MAX_GRANTS: u64 = 256 * 1024;

/// What a plugin asks for in its first lines. Without a grant it has none of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wants {
    #[default]
    Nothing,
    ReadFiles,
    ChangeFiles,
}

/// One folder that a person opened to a plugin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub folder: PathBuf,
    pub write: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Stored {
    grant: Grant,
    /// Of the source that the grant was given to. A changed script has to be allowed again.
    source: String,
}

#[derive(Clone, Debug)]
pub struct Plugin {
    /// The file name without its ending.
    pub id: String,
    pub name: String,
    pub about: String,
    pub wants: Wants,
    pub source: String,
    pub grant: Option<Grant>,
}

/// The folder with the installed plugins.
#[derive(Clone, Debug)]
pub struct Plugins {
    dir: PathBuf,
}

fn hash(source: &str) -> String {
    Sha256::digest(source.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn header(source: &str) -> (String, String, Wants) {
    let mut out = (String::new(), String::new(), Wants::Nothing);
    for line in source.lines().map(str::trim).take_while(|l| l.is_empty() || l.starts_with("//")) {
        let Some((key, value)) = line.trim_start_matches('/').split_once(':') else { continue };
        let value: String = value.trim().chars().filter(|c| !c.is_control()).take(200).collect();
        match key.trim() {
            "name" => out.0 = value.chars().take(60).collect(),
            "about" => out.1 = value,
            "wants" => {
                out.2 = match value.as_str() {
                    "read files" => Wants::ReadFiles,
                    "change files" => Wants::ChangeFiles,
                    _ => Wants::Nothing,
                }
            }
            _ => {}
        }
    }
    out
}

fn read_source(path: &Path) -> Result<String, String> {
    let info = fs::metadata(path).map_err(|_| format!("{} cannot be read.", path.display()))?;
    if !info.is_file() || info.len() > MAX_SOURCE as u64 {
        return Err("A plugin is a text file of at most 64 KB.".into());
    }
    fs::read_to_string(path).map_err(|_| "A plugin is a text file in UTF-8.".into())
}

impl Plugins {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn standard() -> Self {
        Self::new(paths::config_dir().join("plugins"))
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.{EXTENSION}"))
    }

    fn grants(&self) -> BTreeMap<String, Stored> {
        let path = self.dir.join("grants.json");
        let small = fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_GRANTS);
        let read = small.then(|| fs::read(path).ok()).flatten();
        read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn save_grants(&self, grants: &BTreeMap<String, Stored>) -> Result<(), String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec_pretty(grants).map_err(|e| e.to_string())?;
        file::write_atomic(&self.dir.join("grants.json"), &bytes, true).map_err(|e| e.to_string())
    }

    /// All installed plugins by name.
    pub fn list(&self) -> Vec<Plugin> {
        let grants = self.grants();
        let mut out: Vec<Plugin> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                if path.extension()? != EXTENSION {
                    return None;
                }
                let id = path.file_stem()?.to_str()?.to_string();
                let source = read_source(&path).ok()?;
                let (name, about, wants) = header(&source);
                let grant = grants.get(&id).filter(|s| s.source == hash(&source) && wants != Wants::Nothing).map(|s| s.grant.clone());
                Some(Plugin { name: if name.is_empty() { id.clone() } else { name }, id, about, wants, source, grant })
            })
            .take(MAX_PLUGINS)
            .collect();
        out.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        out
    }

    /// Copies a script in after checking that it can be read. It has no access to anything yet.
    pub fn install(&self, from: &Path) -> Result<String, String> {
        let source = read_source(from)?;
        Program::parse(&source).map_err(|e| e.to_string())?;
        let stem = from.file_stem().and_then(|s| s.to_str()).unwrap_or("plugin");
        let mut id: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(60).collect();
        if id.is_empty() {
            id = "plugin".into();
        }
        if !self.path(&id).exists() && self.list().len() >= MAX_PLUGINS {
            return Err("There are too many plugins. Remove one first.".into());
        }
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        // Installing again replaces the script and forgets what it was allowed.
        self.allow(&id, None)?;
        file::write_atomic(&self.path(&id), source.as_bytes(), true).map_err(|e| e.to_string())?;
        Ok(id)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.allow(id, None)?;
        fs::remove_file(self.path(id)).map_err(|e| e.to_string())
    }

    /// Opens a folder to a plugin, or takes it back with `None`. Writing needs a plugin that asks for it.
    pub fn allow(&self, id: &str, folder: Option<&Path>) -> Result<(), String> {
        let mut grants = self.grants();
        match folder {
            None => {
                if grants.remove(id).is_none() {
                    return Ok(());
                }
            }
            Some(folder) => {
                let source = read_source(&self.path(id))?;
                let wants = header(&source).2;
                if wants == Wants::Nothing {
                    return Err("This plugin does not ask for files.".into());
                }
                if !folder.is_dir() {
                    return Err(format!("{} is not a folder.", folder.display()));
                }
                let folder = std::path::absolute(folder).map_err(|e| e.to_string())?;
                grants.insert(id.into(), Stored { grant: Grant { folder, write: wants == Wants::ChangeFiles }, source: hash(&source) });
            }
        }
        self.save_grants(&grants)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;

    #[test]
    fn plugins_are_installed_allowed_and_removed() {
        let dir = TempDir::new();
        let store = Plugins::new(dir.join("plugins"));
        let from = dir.join("My Tool.vouyplugin");
        fs::write(&from, "// name: Tool\n// about: Does a thing.\n// wants: read files\nprint(1);").unwrap();
        let id = store.install(&from).unwrap();
        assert_eq!(id, "my-tool");
        let p = store.list().remove(0);
        assert_eq!((p.name.as_str(), p.wants, p.grant), ("Tool", Wants::ReadFiles, None));
        store.allow(&id, Some(&dir.path)).unwrap();
        assert!(!store.list()[0].grant.as_ref().unwrap().write);
        fs::write(store.path(&id), "// wants: change files\n").unwrap();
        assert_eq!(store.list()[0].grant, None, "a changed script has to be allowed again");
        store.allow(&id, Some(&dir.path)).unwrap();
        store.install(&from).unwrap();
        assert_eq!(store.list()[0].grant, None);
        store.remove(&id).unwrap();
        assert!(store.list().is_empty());
        fs::write(&from, "let ;").unwrap();
        assert!(store.install(&from).unwrap_err().starts_with("Line 1"));
    }
}
