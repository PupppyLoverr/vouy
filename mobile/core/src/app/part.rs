use std::any::Any;
use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

pub trait Part: Serialize + DeserializeOwned + Default + Clone + Send + Sync + 'static {
    const NAME: &'static str;
}

#[derive(Default)]
pub struct Parts {
    file: PathBuf,
    raw: serde_json::Map<String, Value>,
    live: HashMap<&'static str, Box<dyn Any + Send + Sync>>,
}

impl Parts {
    pub fn open(file: PathBuf) -> Self {
        let raw = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, raw, live: HashMap::new() }
    }

    pub fn get<P: Part>(&mut self) -> &P {
        let raw = &self.raw;
        self.live
            .entry(P::NAME)
            .or_insert_with(|| {
                Box::new(raw.get(P::NAME).and_then(|v| serde_json::from_value::<P>(v.clone()).ok()).unwrap_or_default())
            })
            .downcast_ref()
            .expect("two parts share a name")
    }

    pub fn set<P: Part>(&mut self, change: impl FnOnce(&mut P)) {
        let mut now = self.get::<P>().clone();
        change(&mut now);
        if let Ok(v) = serde_json::to_value(&now) {
            self.raw.insert(P::NAME.into(), v);
        }
        self.live.insert(P::NAME, Box::new(now));
        self.save();
    }

    fn save(&self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let new = self.file.with_extension("new");
        if serde_json::to_vec(&self.raw).is_ok_and(|b| std::fs::write(&new, b).is_ok()) {
            let _ = std::fs::rename(&new, &self.file);
        }
    }

    pub fn wipe(&mut self) {
        self.raw.clear();
        self.live.clear();
        self.save();
    }
}
