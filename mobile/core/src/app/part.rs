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
    broke: bool,
}

impl Parts {
    pub fn open(file: PathBuf) -> Self {
        let raw = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, raw, live: HashMap::new(), broke: false }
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

    fn save(&mut self) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let new = self.file.with_extension("new");
        let saved = serde_json::to_vec(&self.raw).is_ok_and(|b| std::fs::write(&new, b).is_ok()) && std::fs::rename(&new, &self.file).is_ok();
        self.broke |= !saved;
    }

    pub fn broke(&mut self) -> bool {
        std::mem::take(&mut self.broke)
    }

    pub fn wipe(&mut self) {
        self.raw.clear();
        self.live.clear();
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Clone, Default, Serialize, Deserialize)]
    struct Pick {
        on: bool,
    }

    impl Part for Pick {
        const NAME: &'static str = "pick";
    }

    #[test]
    fn a_setting_that_cannot_be_written_says_so() {
        let dir = std::env::temp_dir().join(format!("vouy-parts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("app.json")).expect("a folder in the way");
        let mut parts = Parts::open(dir.join("app.json"));
        parts.set::<Pick>(|p| p.on = true);
        assert!(parts.get::<Pick>().on);
        assert!(parts.broke());
        assert!(!parts.broke());
        let mut good = Parts::open(dir.join("good.json"));
        good.set::<Pick>(|p| p.on = true);
        assert!(!good.broke());
        assert!(Parts::open(dir.join("good.json")).get::<Pick>().on);
        let _ = std::fs::remove_dir_all(dir);
    }
}
