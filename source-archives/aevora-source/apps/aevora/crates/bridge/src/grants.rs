use crate::ops::turns;
use core_model::{Id, Ref, RefKind, brand, fsx, time};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const FORMAT: &str = "aevora-grants";
const VERSION: u64 = 1;
const NAME_CHARS: usize = 40;
const USED_EVERY_SECONDS: i64 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    None,
    View,
    Edit,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Level::None => "none",
            Level::View => "view",
            Level::Edit => "edit",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Level::None, Level::View, Level::Edit].into_iter().find(|l| l.label() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Canvases {
    All,
    /// These, and the ones the agent made itself.
    Only(Vec<Id>),
}

/// What a person lets an agent do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub canvases: Canvases,
    /// For the canvases in `canvases`.
    pub level: Level,
    /// Removing objects without asking a person each time.
    #[serde(default)]
    pub may_delete: bool,
    /// Tasks, projects and events. Agents never change projects and events.
    #[serde(default)]
    pub tasks: Level,
    /// Notes and documents.
    #[serde(default)]
    pub notes: Level,
}

impl Access {
    pub fn sees_canvas(&self, id: &Id) -> bool {
        self.level >= Level::View
            && match &self.canvases {
                Canvases::All => true,
                Canvases::Only(list) => list.contains(id),
            }
    }

    pub fn level_for(&self, kind: RefKind) -> Level {
        match kind {
            RefKind::Note | RefKind::Document => self.notes,
            RefKind::Task | RefKind::Event | RefKind::Project => self.tasks,
            RefKind::Canvas => self.level,
        }
    }

    pub fn sees(&self, what: &Ref) -> bool {
        match what.kind {
            RefKind::Canvas => self.sees_canvas(&what.id),
            kind => self.level_for(kind) >= Level::View,
        }
    }

    /// New links in place of old ones. The agent was never told about the ones
    /// it may not see, so those stay.
    pub(crate) fn with_hidden(&self, old: &[Ref], mut new: Vec<Ref>) -> Vec<Ref> {
        new.extend(old.iter().filter(|l| !self.sees(l)).cloned());
        new
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub id: Id,
    /// No two grants of a workspace share a name, because changes on a canvas
    /// are remembered by it.
    pub name: String,
    /// SHA-256 of the secret, in hex.
    pub hash: String,
    pub created: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<Timestamp>,
    #[serde(flatten)]
    pub access: Access,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked: Option<Timestamp>,
}

impl Grant {
    pub fn is_active(&self) -> bool {
        self.revoked.is_none()
    }
}

/// Where the bridge keeps its files in a workspace.
pub fn agents_dir(workspace: &Path) -> PathBuf {
    workspace.join(format!(".{}", brand::SLUG)).join("agents")
}

/// The agents a person let into one workspace. Each call reads the file again,
/// so that taking access away works at once in every process.
pub struct Grants {
    dir: PathBuf,
}

impl Grants {
    pub fn of(workspace: &Path) -> Self {
        Self { dir: agents_dir(workspace) }
    }

    fn path(&self) -> PathBuf {
        self.dir.join("grants.json")
    }

    fn read(&self) -> Result<Vec<Grant>, String> {
        let bytes = match std::fs::read(self.path()) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error.to_string()),
        };
        let mut root: Value = serde_json::from_slice(&bytes).map_err(|_| "The list of agents is damaged.")?;
        if root["format"] != FORMAT || root["version"].as_u64() != Some(VERSION) {
            return Err(format!("The list of agents was made by another version of {}.", brand::NAME));
        }
        serde_json::from_value(root["grants"].take()).map_err(|_| "The list of agents is damaged.".into())
    }

    fn edit<T>(&self, change: impl FnOnce(&mut Vec<Grant>) -> T) -> Result<T, String> {
        fsx::create_private_dir(&self.dir).map_err(|e| e.to_string())?;
        let lock = fsx::open_lock(&self.dir.join("grants.lock")).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        let mut grants = self.read()?;
        let before = grants.clone();
        let out = change(&mut grants);
        if grants != before {
            let root = json!({"format": FORMAT, "version": VERSION, "grants": grants});
            let bytes = serde_json::to_vec_pretty(&root).map_err(|e| e.to_string())?;
            fsx::write_atomic(&self.path(), &bytes).map_err(|e| e.to_string())?;
        }
        Ok(out)
    }

    /// Every grant, also the ones that were taken away. Nothing when the file
    /// cannot be read, so that damage never lets anyone in.
    pub fn list(&self) -> Vec<Grant> {
        self.read().unwrap_or_default()
    }

    pub fn problem(&self) -> Option<String> {
        self.read().err()
    }

    pub fn active(&self, id: &Id) -> Option<Grant> {
        self.list().into_iter().find(|g| g.id == *id && g.is_active())
    }

    /// Lets an agent in and writes its secret to a private file in `keys`.
    pub fn add(&self, name: &str, access: Access, keys: &Path) -> Result<Grant, String> {
        let mut random = [0u8; 32];
        getrandom::fill(&mut random).map_err(|e| e.to_string())?;
        let secret = hex(&random);
        let mut grant = Grant {
            id: Id::new("g"),
            name: clean_name(name),
            hash: hash(&secret),
            created: time::now(),
            last_used: None,
            access,
            revoked: None,
        };
        let key = key_path(keys, &grant.id);
        fsx::write_secret(&key, format!("{secret}\n").as_bytes()).map_err(|e| e.to_string())?;
        let stored = self.edit(|grants| {
            grant.name = free_name(&grant.name, grants);
            grants.push(grant.clone());
        });
        if let Err(problem) = stored {
            let _ = std::fs::remove_file(&key);
            return Err(problem);
        }
        Ok(grant)
    }

    /// Changes what an agent may do. Returns the grant as it is now.
    pub fn change(&self, id: &Id, change: impl FnOnce(&mut Access)) -> Result<Option<Grant>, String> {
        self.edit(|grants| {
            let grant = grants.iter_mut().find(|g| g.id == *id && g.is_active())?;
            change(&mut grant.access);
            Some(grant.clone())
        })
    }

    /// Takes access away. The grant stays in the list so that its name in the
    /// history keeps its meaning.
    pub fn revoke(&self, id: &Id, keys: &Path) -> Result<bool, String> {
        let done = self.edit(|grants| {
            let grant = grants.iter_mut().find(|g| g.id == *id && g.is_active());
            grant.map(|g| g.revoked = Some(time::now())).is_some()
        })?;
        let _ = std::fs::remove_file(key_path(keys, id));
        Ok(done)
    }

    /// The grant that this secret opens.
    pub fn check(&self, id: &str, secret: &str) -> Option<Grant> {
        let given = hash(secret);
        self.list().into_iter().find(|g| g.id.as_str() == id && g.is_active() && same(&g.hash, &given))
    }

    /// Notes that an agent was here, at most once a minute.
    pub(crate) fn touch(&self, grant: &Grant) {
        let now = time::now();
        if grant.last_used.is_none_or(|at| now.as_second() - at.as_second() >= USED_EVERY_SECONDS) {
            let _ = self.edit(|grants| {
                if let Some(grant) = grants.iter_mut().find(|g| g.id == grant.id) {
                    grant.last_used = Some(now);
                }
            });
        }
    }
}

fn key_path(keys: &Path, id: &Id) -> PathBuf {
    keys.join(format!("{id}.key"))
}

/// The folder for secrets below the settings folder.
pub fn keys_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("agents")
}

pub fn read_key(keys: &Path, id: &Id) -> Option<String> {
    std::fs::read_to_string(key_path(keys, id)).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn clean_name(name: &str) -> String {
    let forward = name.chars().filter(|c| !turns(*c));
    let clean: String = forward.map(|c| if c.is_control() { ' ' } else { c }).take(NAME_CHARS).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() { "Agent".into() } else { clean }
}

fn free_name(name: &str, grants: &[Grant]) -> String {
    let taken = |n: &str| n.eq_ignore_ascii_case("you") || grants.iter().any(|g| g.name.eq_ignore_ascii_case(n));
    let mut free = name.to_string();
    let mut n = 2;
    while taken(&free) {
        free = format!("{name} {n}");
        n += 1;
    }
    free
}

pub(crate) fn hash(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Compares without stopping at the first difference.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && std::hint::black_box(a.bytes().zip(b.bytes()).fold(0, |out, (a, b)| out | (a ^ b))) == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{everything, scratch};

    #[test]
    fn only_the_right_secret_opens_a_grant() {
        let (root, keys) = (scratch("grants"), scratch("grants-keys"));
        let grants = Grants::of(&root);
        let one = grants.add("Vouy", everything(), &keys).unwrap();
        let two = grants.add("Vouy", everything(), &keys).unwrap();
        let secret = read_key(&keys, &one.id).unwrap();
        assert_eq!(secret.len(), 64);
        assert_eq!(grants.check(one.id.as_str(), &secret).unwrap().id, one.id);
        assert!(grants.check(two.id.as_str(), &secret).is_none());
        assert!(grants.check(one.id.as_str(), "").is_none());
        assert!(grants.check("", &secret).is_none());
        assert!(!std::fs::read_to_string(grants.path()).unwrap().contains(&secret));
    }

    #[test]
    fn names_stay_apart_even_after_access_was_taken_away() {
        let (root, keys) = (scratch("grants-name"), scratch("grants-name-keys"));
        let grants = Grants::of(&root);
        let names: Vec<String> = ["Vouy", "vouy", "You", " \n ", &"x".repeat(99)]
            .iter()
            .map(|n| grants.add(n, everything(), &keys).unwrap().name)
            .collect();
        assert_eq!(names[..4], ["Vouy", "vouy 2", "You 2", "Agent"]);
        assert_eq!(names[4].len(), NAME_CHARS);
        grants.revoke(&grants.list()[0].id, &keys).unwrap();
        assert_eq!(grants.add("Vouy", everything(), &keys).unwrap().name, "Vouy 3");
    }

    #[test]
    fn taking_access_away_works_at_once_and_removes_the_secret() {
        let (root, keys) = (scratch("grants-revoke"), scratch("grants-revoke-keys"));
        let grant = Grants::of(&root).add("Vouy", everything(), &keys).unwrap();
        let secret = read_key(&keys, &grant.id).unwrap();
        assert!(Grants::of(&root).revoke(&grant.id, &keys).unwrap());
        assert!(Grants::of(&root).check(grant.id.as_str(), &secret).is_none());
        assert!(read_key(&keys, &grant.id).is_none());
        assert!(!Grants::of(&root).revoke(&grant.id, &keys).unwrap());
    }

    #[test]
    fn a_damaged_or_newer_list_lets_nobody_in_and_is_not_replaced() {
        let (root, keys) = (scratch("grants-bad"), scratch("grants-bad-keys"));
        let grants = Grants::of(&root);
        let grant = grants.add("Vouy", everything(), &keys).unwrap();
        let secret = read_key(&keys, &grant.id).unwrap();
        for text in ["{broken", r#"{"format":"aevora-grants","version":9,"grants":[]}"#] {
            std::fs::write(grants.path(), text).unwrap();
            assert!(grants.check(grant.id.as_str(), &secret).is_none());
            assert!(grants.add("Other", everything(), &keys).is_err());
            assert_eq!(std::fs::read_to_string(grants.path()).unwrap(), text);
            assert!(grants.problem().is_some());
        }
        assert_eq!(std::fs::read_dir(&keys).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn the_list_and_the_secrets_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let (root, keys) = (scratch("grants-mode"), scratch("grants-mode-keys").join("agents"));
        let grants = Grants::of(&root);
        let grant = grants.add("Vouy", everything(), &keys).unwrap();
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&grants.path()), 0o600);
        assert_eq!(mode(&key_path(&keys, &grant.id)), 0o600);
        assert_eq!((mode(&keys), mode(&grants.dir)), (0o700, 0o700));
    }

    #[test]
    fn a_name_is_one_line_that_reads_forward() {
        let (root, keys) = (scratch("grants-name"), scratch("grants-name-keys"));
        let name = "Vouy\n\n\u{202e}seirt \u{2066}again";
        assert_eq!(Grants::of(&root).add(name, everything(), &keys).unwrap().name, "Vouy seirt again");
    }

    #[test]
    fn grants_made_at_the_same_time_are_all_kept() {
        let (root, keys) = (scratch("grants-race"), scratch("grants-race-keys"));
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| Grants::of(&root).add("Vouy", everything(), &keys).unwrap());
            }
        });
        let names: std::collections::BTreeSet<String> = Grants::of(&root).list().into_iter().map(|g| g.name).collect();
        assert_eq!(names.len(), 8);
    }
}
