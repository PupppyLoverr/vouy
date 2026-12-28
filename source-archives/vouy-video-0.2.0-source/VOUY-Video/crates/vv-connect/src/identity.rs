//! The agents that the person made. Each has a name, a colour and a key of its own. A key is shown once, when it is made.
//! Only its digest is kept, in the credential store beside the other secrets, so no file holds a key that could be copied.

use crate::credentials::Store;
use crate::{ConnectError, Result};
use parking_lot::Mutex;
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::time::SystemTime;

/// Every key starts with this, so that a key is recognised as one wherever it turns up.
pub const KEY_PREFIX: &str = "vvk_";
/// The name of the environment variable in which a client that is started as a program gives its key.
pub const KEY_VARIABLE: &str = "VOUY_VIDEO_AGENT_KEY";
const ENTRY: &str = "agents";
/// The number of the next agent. A number is never given twice, or a new agent would pass for one whose key was taken away.
const NEXT: &str = "agents-next";
const NAME_LENGTH: usize = 40;

/// An agent as the person made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCard {
    pub id: u64,
    pub name: String,
    /// 1 to 8.
    pub colour: u8,
    /// Seconds since 1970.
    pub made: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    #[serde(flatten)]
    card: AgentCard,
    digest: String,
}

pub struct Identities {
    store: Store,
    /// The list as last read, with the time the file had then.
    seen: Mutex<Option<(Option<SystemTime>, Vec<Kept>)>>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest_of(key: &str) -> String {
    hex(digest(&SHA256, key.trim().as_bytes()).as_ref())
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Names that mean the person or the built-in assistant. No agent can have them.
pub fn name_is_taken(name: &str) -> bool {
    ["user", "assistant", "person", "the person", "you", "agent"].contains(&name.trim().to_lowercase().as_str())
}

impl Identities {
    pub fn open(store: &Store) -> Self {
        Identities { store: store.same(), seen: Mutex::new(None) }
    }

    pub(crate) fn dir(&self) -> &std::path::Path {
        self.store.dir()
    }

    fn stamp(&self) -> Option<SystemTime> {
        std::fs::metadata(self.store.dir().join("credentials.json")).and_then(|m| m.modified()).ok()
    }

    fn read(&self) -> Vec<Kept> {
        let stamp = self.stamp();
        let mut seen = self.seen.lock();
        if let Some((at, list)) = &*seen
            && *at == stamp
        {
            return list.clone();
        }
        let list: Vec<Kept> = self.store.get(ENTRY).and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        *seen = Some((stamp, list.clone()));
        list
    }

    fn write(&self, list: &[Kept]) -> Result<()> {
        let done = if list.is_empty() { self.store.remove(ENTRY) } else { self.store.set(ENTRY, &serde_json::to_string(list).unwrap_or_default()) };
        *self.seen.lock() = None;
        done.map_err(|e| ConnectError::Invalid(format!("The agent could not be saved: {e}")))
    }

    pub fn list(&self) -> Vec<AgentCard> {
        self.read().into_iter().map(|k| k.card).collect()
    }

    fn find(list: &[Kept], name: &str) -> Option<usize> {
        let wanted = name.trim();
        list.iter().position(|k| k.card.name.eq_ignore_ascii_case(wanted) || k.card.id.to_string() == wanted)
    }

    fn fresh_key() -> String {
        format!("{KEY_PREFIX}{}", crate::net::random_hex(32))
    }

    /// Makes an agent and returns its key. The key is not kept anywhere: show it to the person now.
    pub fn add(&self, name: &str) -> Result<(AgentCard, String)> {
        let name = crate::permissions::visible(name.trim());
        if name.is_empty() || name.chars().count() > NAME_LENGTH {
            return Err(ConnectError::Invalid(format!("Give the agent a name of 1 to {NAME_LENGTH} characters.")));
        }
        if name_is_taken(&name) {
            return Err(ConnectError::Invalid(format!("'{name}' means the person or the assistant here. Choose another name.")));
        }
        let mut list = self.read();
        if Self::find(&list, &name).is_some() {
            return Err(ConnectError::Invalid(format!("There is an agent called '{name}' already. Choose another name, or give it a new key with: config agent key \"{name}\".")));
        }
        let next = self.store.get(NEXT).and_then(|n| n.parse().ok()).unwrap_or(1);
        let id = list.iter().map(|k| k.card.id + 1).max().unwrap_or(1).max(next);
        let colour = (1..=8u8).find(|c| !list.iter().any(|k| k.card.colour == *c)).unwrap_or((list.len() % 8) as u8 + 1);
        let made = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let (card, key) = (AgentCard { id, name, colour, made }, Self::fresh_key());
        list.push(Kept { card: card.clone(), digest: digest_of(&key) });
        self.store.set(NEXT, &(id + 1).to_string()).map_err(|e| ConnectError::Invalid(format!("The agent could not be saved: {e}")))?;
        self.write(&list)?;
        Ok((card, key))
    }

    /// Gives an agent a new key. The old one stops working at once.
    pub fn renew(&self, name: &str) -> Result<(AgentCard, String)> {
        let mut list = self.read();
        let at = Self::find(&list, name).ok_or_else(|| ConnectError::Invalid(format!("There is no agent '{}'.", name.trim())))?;
        let key = Self::fresh_key();
        list[at].digest = digest_of(&key);
        let card = list[at].card.clone();
        self.write(&list)?;
        Ok((card, key))
    }

    /// Removes an agent by name or number. Its key stops working at once.
    pub fn remove(&self, name: &str) -> Result<AgentCard> {
        let mut list = self.read();
        let at = Self::find(&list, name).ok_or_else(|| ConnectError::Invalid(format!("There is no agent '{}'.", name.trim())))?;
        let gone = list.remove(at).card;
        self.write(&list)?;
        Ok(gone)
    }

    /// The agent that a key belongs to.
    pub fn check(&self, key: &str) -> Option<AgentCard> {
        let key = key.trim();
        if !key.starts_with(KEY_PREFIX) {
            return None;
        }
        let given = digest_of(key);
        self.read().into_iter().find(|k| same(&k.digest, &given)).map(|k| k.card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (std::path::PathBuf, Store) {
        let dir = std::env::temp_dir().join(format!("vv-identity-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        (dir.clone(), Store::open_with_key_file(dir))
    }

    #[test]
    fn a_key_names_its_agent_and_nothing_else_does() {
        let (dir, store) = store("keys");
        let all = Identities::open(&store);
        let (cutter, key) = all.add("Cutter").unwrap();
        let (colourist, other) = all.add("Colourist").unwrap();
        assert!(key.starts_with(KEY_PREFIX) && key.len() == KEY_PREFIX.len() + 64 && key != other);
        assert_eq!((cutter.id, cutter.colour, colourist.id, colourist.colour), (1, 1, 2, 2));
        assert_eq!(all.check(&key), Some(cutter.clone()));
        assert_eq!(all.check(&format!(" {other}\n")), Some(colourist.clone()));
        for wrong in ["", "Cutter", "1", &key[..key.len() - 1], &format!("{key}0"), &key.replace("vvk_", "vvk-"), &digest_of(&key)] {
            assert_eq!(all.check(wrong), None, "{wrong}");
        }
        // Another program that opens the same folder sees the same agents, and a change by one is seen by the other.
        let second = Identities::open(&Store::open_with_key_file(dir.clone()));
        assert_eq!(second.check(&key), Some(cutter.clone()));
        let (same_agent, new_key) = second.renew("cutter").unwrap();
        assert_eq!(same_agent, cutter);
        assert!(all.check(&key).is_none() && all.check(&new_key) == Some(cutter.clone()), "the old key stopped and the new one works");
        assert_eq!(second.remove("2").unwrap(), colourist);
        assert!(all.check(&other).is_none() && all.list() == vec![cutter]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_number_is_never_given_twice() {
        let (dir, store) = store("numbers");
        let all = Identities::open(&store);
        all.add("Cutter").unwrap();
        all.remove("Cutter").unwrap();
        assert_eq!(all.add("Grader").unwrap().0.id, 2, "the film knows an agent by its number");
        all.remove("Grader").unwrap();
        let again = Identities::open(&Store::open_with_key_file(dir.clone()));
        assert_eq!(again.add("Cutter").unwrap().0.id, 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn no_file_holds_a_key() {
        let (dir, store) = store("files");
        let all = Identities::open(&store);
        let (_, key) = all.add("Cutter").unwrap();
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let bytes = std::fs::read(entry.path()).unwrap_or_default();
            let text = String::from_utf8_lossy(&bytes);
            assert!(!text.contains(&key) && !text.contains(&key[KEY_PREFIX.len()..]) && !text.contains(&digest_of(&key)), "{}", entry.path().display());
        }
        assert!(store.get(ENTRY).is_some_and(|kept| !kept.contains(&key) && kept.contains(&digest_of(&key))));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn names_are_one_each_and_never_the_person() {
        let (dir, store) = store("names");
        let all = Identities::open(&store);
        all.add("Cutter").unwrap();
        for bad in ["", "  ", "cutter", "CUTTER ", "user", "Assistant", "the person", "You", "Agent", &"x".repeat(41)] {
            assert!(all.add(bad).is_err(), "{bad:?}");
        }
        assert_eq!(all.list().len(), 1);
        assert!(all.remove("nobody").is_err() && all.renew("nobody").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
