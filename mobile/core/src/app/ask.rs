use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::de::DeserializeOwned;
use serde_json::Value;

const FRESH: i64 = 20;
const MOST: usize = 300;
pub const SLOW: Duration = Duration::from_secs(10);
pub const SLOW_WORDS: &str = "Your server is slow to answer.";

pub struct Asked<T> {
    pub data: Option<Arc<T>>,
    pub error: Option<String>,
    pub busy: bool,
}

impl<T> Asked<T> {
    pub fn empty() -> Self {
        Self { data: None, error: None, busy: true }
    }
}

#[derive(Default)]
struct Entry {
    raw: Option<Value>,
    typed: HashMap<TypeId, Arc<dyn Any + Send + Sync>>,
    error: Option<String>,
    at: i64,
    stale: bool,
    busy: bool,
    since: Option<Instant>,
    slow: bool,
    bent: bool,
    before: Option<Value>,
    open: u32,
}

impl Entry {
    fn waits_long(&self) -> bool {
        self.busy && self.raw.is_none() && self.error.is_none() && self.since.is_some_and(|s| s.elapsed() >= SLOW)
    }
}

#[derive(Default)]
pub struct Answers {
    all: HashMap<String, Entry>,
    pub faults: Vec<String>,
    pub refused: Vec<String>,
    guessed: Vec<String>,
}

fn keep(list: &mut Vec<String>, line: String) {
    if list.len() >= 50 {
        list.remove(0);
    }
    list.push(line);
}

fn full(v: Value) -> Value {
    match v {
        Value::Object(o) => o.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, full(v))).collect(),
        Value::Array(a) => a.into_iter().map(full).collect(),
        v => v,
    }
}

pub fn name(server: &str, op: &str, args: &Value) -> String {
    format!("{server} {op} {args}")
}

fn within(key: &str, server: &str, area: &str) -> bool {
    let mut parts = key.splitn(3, ' ');
    parts.next() == Some(server) && parts.next().is_some_and(|op| op == area || op.split_once('.').is_some_and(|(a, _)| a == area))
}

impl Answers {
    pub fn empty(&self, key: &str) -> bool {
        self.all.get(key).is_none_or(|e| e.raw.is_none() && e.error.is_none())
    }

    pub fn read<T: DeserializeOwned + Send + Sync + 'static>(&mut self, key: &str, now: i64) -> (Asked<T>, bool) {
        self.look(key, now, false)
    }

    pub fn read_once<T: DeserializeOwned + Send + Sync + 'static>(&mut self, key: &str, now: i64) -> (Asked<T>, bool) {
        self.look(key, now, true)
    }

    fn look<T: DeserializeOwned + Send + Sync + 'static>(&mut self, key: &str, now: i64, once: bool) -> (Asked<T>, bool) {
        if self.all.len() > MOST {
            let mut ages: Vec<i64> = self.all.values().map(|e| e.at).collect();
            ages.sort_unstable();
            let old = ages[ages.len() / 2];
            self.all.retain(|k, e| e.busy || e.at > old || k == key);
        }
        let e = self.all.entry(key.into()).or_insert_with(|| Entry { stale: true, ..Default::default() });
        let wants = !e.busy && (e.stale || (!once && e.error.is_none() && now - e.at > FRESH));
        if wants {
            (e.busy, e.since, e.slow) = (true, Some(Instant::now()), false);
        }
        e.slow = e.waits_long();
        let mut error = e.error.clone();
        if e.slow {
            error = Some(SLOW_WORDS.into());
        }
        let mut bad = None;
        let data = match e.typed.get(&TypeId::of::<T>()) {
            Some(d) => d.clone().downcast::<T>().ok(),
            None => match e.raw.as_ref().map(|raw| serde_json::from_value::<T>(raw.clone()).or_else(|_| serde_json::from_value(full(raw.clone())))) {
                Some(Ok(v)) => {
                    let v = Arc::new(v);
                    e.typed.insert(TypeId::of::<T>(), v.clone());
                    Some(v)
                }
                Some(Err(why)) => {
                    bad = Some(format!("{key}: {why}"));
                    error.get_or_insert_with(|| "The server answered something this app can't read. Update both.".into());
                    None
                }
                None => None,
            },
        };
        let busy = e.busy;
        if let Some(bad) = bad.filter(|b| !self.faults.contains(b)) {
            keep(&mut self.faults, bad);
        }
        (Asked { data, error, busy }, wants)
    }

    pub fn store(&mut self, key: &str, got: Result<Value, String>, now: i64) -> bool {
        let Some(e) = self.all.get_mut(key) else { return false };
        (e.busy, e.stale, e.at, e.slow) = (false, false, now, false);
        if std::mem::take(&mut e.bent) && got.is_ok() {
            e.stale = true;
            return true;
        }
        match got {
            Ok(v) => {
                e.before = None;
                self.guessed.retain(|k| k != key);
                let same = e.raw.as_ref() == Some(&v) && e.error.is_none();
                if !same {
                    e.raw = Some(v);
                    e.typed.clear();
                    e.error = None;
                }
                !same
            }
            Err(why) => {
                keep(&mut self.refused, format!("{key}: {why}"));
                e.error = Some(why);
                true
            }
        }
    }

    pub fn change(&mut self, key: &str, f: impl FnOnce(&mut Value)) {
        if let Some(e) = self.all.get_mut(key)
            && let Some(raw) = &mut e.raw
        {
            e.before.get_or_insert_with(|| raw.clone());
            f(raw);
            e.typed.clear();
            e.bent |= e.busy;
            if !self.guessed.iter().any(|k| k == key) {
                keep(&mut self.guessed, key.to_string());
            }
        }
    }

    pub fn hold(&mut self, server: &str, area: &str) -> Vec<String> {
        let (mine, rest) = std::mem::take(&mut self.guessed).into_iter().partition(|k| within(k, server, area));
        self.guessed = rest;
        for k in &mine {
            if let Some(e) = self.all.get_mut(k) {
                e.open += 1;
            }
        }
        mine
    }

    pub fn settle(&mut self, keys: &[String], ok: bool) -> bool {
        let mut back = false;
        for k in keys {
            let Some(e) = self.all.get_mut(k) else { continue };
            e.open = e.open.saturating_sub(1);
            if !ok && let Some(old) = e.before.take() {
                e.raw = Some(old);
                e.typed.clear();
                back = true;
            } else if e.open == 0 {
                e.before = None;
            }
        }
        back
    }

    pub fn forget(&mut self, server: &str, area: &str) {
        for (key, e) in &mut self.all {
            if within(key, server, area) {
                e.stale = true;
                if e.slow {
                    (e.busy, e.slow) = (false, false);
                }
            }
        }
    }

    pub fn waits_long(&self, key: &str) -> bool {
        self.all.get(key).is_some_and(Entry::waits_long)
    }

    pub fn busy(&self) -> Vec<String> {
        self.all.iter().filter(|(_, e)| e.busy).map(|(k, _)| k.clone()).collect()
    }

    pub fn retry_failed(&mut self) {
        self.all.values_mut().filter(|e| e.error.is_some() && !e.busy).for_each(|e| e.stale = true);
    }

    pub fn drop_server(&mut self, server: &str) {
        self.all.retain(|k, _| k.split(' ').next() != Some(server));
        self.guessed.retain(|k| k.split(' ').next() != Some(server));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn age(a: &mut Answers, key: &str) {
        if let Some(e) = a.all.get_mut(key) {
            e.since = Instant::now().checked_sub(SLOW);
        }
    }

    #[test]
    fn an_empty_field_never_hides_the_whole_answer() {
        #[derive(Default, serde::Deserialize)]
        #[serde(default)]
        struct Main {
            branch: String,
            files: Vec<Option<u8>>,
        }
        let mut a = Answers::default();
        a.read::<Main>("a", 0);
        a.store("a", Ok(json!({"branch": null, "files": [1, null]})), 0);
        let got = a.read::<Main>("a", 0).0;
        assert!(got.error.is_none() && a.faults.is_empty());
        let main = got.data.expect("an answer");
        assert_eq!((main.branch.as_str(), main.files.as_slice()), ("", [Some(1), None].as_slice()));
    }

    #[test]
    fn an_answer_for_a_removed_server_is_dropped() {
        let mut a = Answers::default();
        let key = name("office", "usage.get", &json!({}));
        let (_, wants) = a.read::<Value>(&key, 100);
        assert!(wants);
        a.drop_server("office");
        assert!(!a.store(&key, Ok(json!({"cost": 3})), 101));
        let (got, _) = a.read::<Value>(&key, 102);
        assert!(got.data.is_none());
    }

    #[test]
    fn an_answer_that_was_asked_is_kept() {
        let mut a = Answers::default();
        let key = name("office", "usage.get", &json!({}));
        let _ = a.read::<Value>(&key, 100);
        assert!(a.store(&key, Ok(json!({"cost": 3})), 101));
        let (got, wants) = a.read::<Value>(&key, 102);
        assert_eq!(got.data.as_deref(), Some(&json!({"cost": 3})));
        assert!(!wants);
    }

    #[test]
    fn a_slow_answer_turns_into_words_and_can_be_asked_again() {
        let mut a = Answers::default();
        let key = "s files.list {}";
        let (got, wants) = a.read::<Value>(key, 100);
        assert!(wants && got.busy && got.error.is_none());
        let (got, wants) = a.read::<Value>(key, 100);
        assert!(!wants && got.error.is_none() && !a.waits_long(key));
        age(&mut a, key);
        assert!(a.waits_long(key));
        let (got, wants) = a.read::<Value>(key, 100);
        assert!(!wants && got.busy);
        assert_eq!(got.error.as_deref(), Some(SLOW_WORDS));
        a.forget("s", "files");
        let (got, wants) = a.read::<Value>(key, 100);
        assert!(wants && got.error.is_none());
        a.store(key, Ok(json!({"a": 1})), 100);
        age(&mut a, key);
        let (got, _) = a.read::<Value>(key, 100);
        assert!(got.error.is_none() && got.data.is_some());
    }

    #[test]
    fn a_refresh_that_is_slow_keeps_the_old_answer_quietly() {
        let mut a = Answers::default();
        let key = "s files.list {}";
        a.read::<Value>(key, 0);
        a.store(key, Ok(json!({"a": 1})), 0);
        a.forget("s", "files");
        let (_, wants) = a.read::<Value>(key, 1);
        assert!(wants);
        age(&mut a, key);
        let (got, _) = a.read::<Value>(key, 1);
        assert!(got.error.is_none() && got.data.is_some());
    }

    fn words(a: &mut Answers, key: &str) -> Value {
        a.read::<Value>(key, 0).0.data.map(|d| d["words"].clone()).unwrap_or_default()
    }

    #[test]
    fn a_guess_goes_back_when_its_save_fails() {
        let mut a = Answers::default();
        let key = "s knows.rule {}";
        a.read::<Value>(key, 0);
        a.store(key, Ok(json!({"words": "old"})), 0);
        a.change(key, |v| v["words"] = json!("new"));
        let held = a.hold("s", "knows");
        assert_eq!(held, [key]);
        assert!(a.settle(&held, false));
        assert_eq!(words(&mut a, key), "old");
        a.change(key, |v| v["words"] = json!("one"));
        a.change(key, |v| v["words"] = json!("two"));
        let held = a.hold("s", "knows");
        assert!(a.hold("s", "knows").is_empty());
        assert!(a.settle(&held, false));
        assert_eq!(words(&mut a, key), "old", "two guesses in a row both go");
        a.change(key, |v| v["words"] = json!("kept"));
        let first = a.hold("s", "knows");
        a.change(key, |v| v["words"] = json!("later"));
        let second = a.hold("s", "knows");
        assert!(!a.settle(&first, true));
        assert_eq!(words(&mut a, key), "later", "a save that worked keeps the guess");
        assert!(a.settle(&second, false));
        assert_eq!(words(&mut a, key), "old");
    }

    #[test]
    fn a_fresh_answer_forgets_what_was_there_before_a_guess() {
        let mut a = Answers::default();
        let key = "s knows.rule {}";
        a.read::<Value>(key, 0);
        a.store(key, Ok(json!({"words": "old"})), 0);
        a.change(key, |v| v["words"] = json!("new"));
        let held = a.hold("s", "knows");
        assert!(a.hold("s", "crew").is_empty() && a.hold("t", "knows").is_empty());
        a.all.get_mut(key).unwrap().stale = true;
        a.read::<Value>(key, 1);
        a.store(key, Ok(json!({"words": "server"})), 1);
        assert!(!a.settle(&held, false));
        assert_eq!(words(&mut a, key), "server");
        a.change(key, |v| v["words"] = json!("orphan"));
        a.store(key, Ok(json!({"words": "server"})), 2);
        assert!(a.hold("s", "knows").is_empty(), "a fresh answer drops the guess it replaced");
    }

    #[test]
    fn a_big_file_is_not_fetched_again_until_it_changes() {
        let mut a = Answers::default();
        let key = "s studio.read {}";
        assert!(a.empty(key) && a.read_once::<Value>(key, 0).1);
        a.store(key, Ok(json!({"file": "bytes"})), 0);
        assert!(!a.empty(key) && !a.read_once::<Value>(key, FRESH * 50).1);
        assert!(a.read::<Value>(key, FRESH * 50).1, "anything else still looks again");
        a.store(key, Ok(json!({"file": "bytes"})), FRESH * 50);
        a.forget("s", "studio");
        assert!(a.read_once::<Value>(key, FRESH * 50).1);
    }

    #[test]
    fn an_answer_asked_before_a_change_does_not_undo_it() {
        let mut a = Answers::default();
        let key = "s studio.read {}";
        let _ = a.read::<Value>(key, 0);
        a.store(key, Ok(json!({"words": "old"})), 0);
        a.all.get_mut(key).unwrap().stale = true;
        let (_, wants) = a.read::<Value>(key, 1);
        assert!(wants);
        a.change(key, |v| v["words"] = json!("new"));
        assert!(a.store(key, Ok(json!({"words": "old"})), 2), "the screen is drawn again so it asks again");
        let (got, wants) = a.read::<Value>(key, 2);
        assert_eq!(got.data.unwrap()["words"], "new");
        assert!(wants, "it asks again for what the server has now");
        a.store(key, Ok(json!({"words": "new"})), 3);
        let (got, wants) = a.read::<Value>(key, 3);
        assert_eq!((got.data.unwrap()["words"].as_str(), wants), (Some("new"), false));
    }
}
