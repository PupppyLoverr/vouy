//! Settings of providers and chat models that are not secret, such as the default model or the address of a local server.
//! They live in `providers.json` next to the credential store.

use crate::credentials::{Store, write_private};
use crate::{ConnectError, Result};
use serde_json::{Map, Value};

impl Store {
    /// A setting of a provider, such as `model` or `base_url`.
    pub fn setting(&self, provider: &str, name: &str) -> Option<String> {
        let mut cell = self.settings_cell().lock();
        let all = cell.get_or_insert_with(|| self.load_settings());
        let value = all.get(provider)?.get(name)?;
        match value {
            Value::String(s) => (!s.trim().is_empty()).then(|| s.trim().to_owned()),
            Value::Null => None,
            other => Some(other.to_string()),
        }
    }

    /// Changes a setting, or goes back to the built-in value with None. Keys do not belong here.
    pub fn set_setting(&self, provider: &str, name: &str, value: Option<&str>) -> Result<()> {
        if name == "base_url" && value.is_some_and(|v| crate::net::origin(v.trim()).is_none()) {
            return Err(ConnectError::Invalid("The address must start with https:// or http://.".into()));
        }
        let mut cell = self.settings_cell().lock();
        // Read again, since another running copy may have changed the file.
        let mut all = self.load_settings();
        let entry = all.entry(provider.to_owned()).or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        if let Some(map) = entry.as_object_mut() {
            match value.map(str::trim).filter(|v| !v.is_empty()) {
                Some(v) => map.insert(name.to_owned(), v.into()),
                None => map.remove(name),
            };
        }
        let file = self.dir().join("providers.json");
        let text = serde_json::to_vec_pretty(&all).unwrap_or_default();
        write_private(&file, &text).map_err(|e| crate::net::unwritable(&file, &e))?;
        *cell = Some(all);
        Ok(())
    }

    fn load_settings(&self) -> Map<String, Value> {
        std::fs::read(self.dir().join("providers.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_goes_back() {
        let store = Store::open_with_key_file(crate::testing::folder("settings"));
        assert_eq!(store.setting("local", "base_url"), None);
        assert!(store.set_setting("local", "base_url", Some("127.0.0.1:8188")).is_err());
        store.set_setting("local", "base_url", Some(" http://127.0.0.1:8188 ")).unwrap();
        store.set_setting("local", "model", Some("a")).unwrap();
        assert_eq!(store.setting("local", "base_url").as_deref(), Some("http://127.0.0.1:8188"));
        let again = Store::open_with_key_file(store.dir().to_owned());
        assert_eq!(again.setting("local", "model").as_deref(), Some("a"));
        again.set_setting("local", "model", None).unwrap();
        assert_eq!(again.setting("local", "model"), None);
        assert_eq!(again.setting("local", "base_url").as_deref(), Some("http://127.0.0.1:8188"));
    }
}
