use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::Value;

const FRESH: i64 = 20;
const MOST: usize = 300;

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
    bent: bool,
}

#[derive(Default)]
pub struct Answers {
    all: HashMap<String, Entry>,
    pub faults: Vec<String>,
    pub refused: Vec<String>,
}

fn keep(list: &mut Vec<String>, line: String) {
    if list.len() >= 50 {
        list.remove(0);
    }
    list.push(line);
}

pub fn name(server: &str, op: &str, args: &Value) -> String {
    format!("{server} {op} {args}")
}

impl Answers {
    pub fn read<T: DeserializeOwned + Send + Sync + 'static>(&mut self, key: &str, now: i64) -> (Asked<T>, bool) {
        if self.all.len() > MOST {
            let mut ages: Vec<i64> = self.all.values().map(|e| e.at).collect();
            ages.sort_unstable();
            let old = ages[ages.len() / 2];
            self.all.retain(|k, e| e.busy || e.at > old || k == key);
        }
        let e = self.all.entry(key.into()).or_insert_with(|| Entry { stale: true, ..Default::default() });
        let wants = !e.busy && (e.stale || (e.error.is_none() && now - e.at > FRESH));
        if wants {
            e.busy = true;
        }
        let mut error = e.error.clone();
        let mut bad = None;
        let data = match e.typed.get(&TypeId::of::<T>()) {
            Some(d) => d.clone().downcast::<T>().ok(),
            None => match e.raw.as_ref().map(|raw| serde_json::from_value::<T>(raw.clone())) {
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
        let e = self.all.entry(key.into()).or_default();
        (e.busy, e.stale, e.at) = (false, false, now);
        if std::mem::take(&mut e.bent) && got.is_ok() {
            e.stale = true;
            return true;
        }
        match got {
            Ok(v) => {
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
            f(raw);
            e.typed.clear();
            e.bent |= e.busy;
        }
    }

    pub fn forget(&mut self, server: &str, area: &str) {
        for (key, e) in &mut self.all {
            let mut parts = key.splitn(3, ' ');
            let hit = parts.next() == Some(server)
                && parts.next().is_some_and(|op| op == area || op.split_once('.').is_some_and(|(a, _)| a == area));
            if hit {
                e.stale = true;
            }
        }
    }

    pub fn busy(&self) -> Vec<String> {
        self.all.iter().filter(|(_, e)| e.busy).map(|(k, _)| k.clone()).collect()
    }

    pub fn retry_failed(&mut self) {
        self.all.values_mut().filter(|e| e.error.is_some() && !e.busy).for_each(|e| e.stale = true);
    }

    pub fn drop_server(&mut self, server: &str) {
        self.all.retain(|k, _| k.split(' ').next() != Some(server));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_asked_before_a_change_does_not_undo_it() {
        let mut a = Answers::default();
        let key = "s studio.read {}";
        let _ = a.read::<Value>(key, 0);
        a.store(key, Ok(serde_json::json!({"words": "old"})), 0);
        a.all.get_mut(key).unwrap().stale = true;
        let (_, wants) = a.read::<Value>(key, 1);
        assert!(wants);
        a.change(key, |v| v["words"] = serde_json::json!("new"));
        assert!(a.store(key, Ok(serde_json::json!({"words": "old"})), 2), "the screen is drawn again so it asks again");
        let (got, wants) = a.read::<Value>(key, 2);
        assert_eq!(got.data.unwrap()["words"], "new");
        assert!(wants, "it asks again for what the server has now");
        a.store(key, Ok(serde_json::json!({"words": "new"})), 3);
        let (got, wants) = a.read::<Value>(key, 3);
        assert_eq!((got.data.unwrap()["words"].as_str(), wants), (Some("new"), false));
    }
}
