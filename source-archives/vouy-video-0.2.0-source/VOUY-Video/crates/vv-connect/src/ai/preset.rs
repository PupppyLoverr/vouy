//! The services a person can pick, as data. They come from the pages of the services and their published
//! specifications, read on the date each entry names. None was contacted, so none is shown as working before a person
//! has tried it with a key of their own. No models are named here: they come from the list of the service.

use super::{Connection, Protocol, SignIn};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

const PRESETS: &str = include_str!("presets.json");

/// The three groups of the list a person picks from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// A service of someone else, with a key.
    Cloud,
    /// A program on this computer. Nothing is paid and no key is needed.
    ThisComputer,
    /// An address the person enters.
    OwnAddress,
}

/// What the pages of a service say about using it for nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Free {
    /// None means that no statement was found.
    pub stated: Option<bool>,
    pub text: String,
    /// The day this was read, since such things change.
    pub read_on: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preset {
    #[serde(flatten)]
    pub connection: Connection,
    pub group: Group,
    /// What the service is, in one sentence.
    pub about: String,
    /// The page where a person makes a key. Empty when there is none.
    #[serde(default)]
    pub key_page: String,
    #[serde(default)]
    pub free: Free,
    /// What a person should know before the first request.
    #[serde(default)]
    pub note: String,
    /// The address with `{}` for the part the person fills in, such as the name of their resource.
    #[serde(default)]
    pub address_form: String,
    /// An example for the empty address field.
    #[serde(default)]
    pub address_hint: String,
    /// An example for the empty model field, when the service has its own word for a model.
    #[serde(default)]
    pub model_hint: String,
}

impl Preset {
    pub fn name(&self) -> &str {
        &self.connection.name
    }

    /// Whether the service cannot be used without a key.
    pub fn needs_key(&self) -> bool {
        self.connection.sign_in != SignIn::None
    }

    /// Whether the person has to enter the address, or a part of it.
    pub fn needs_address(&self) -> bool {
        self.connection.base().is_empty() && self.connection.protocol != Protocol::VouyApp
    }

    /// The address from what a person typed: a whole one, one without its scheme, or only their own part of it.
    pub(super) fn address(&self, typed: &str) -> String {
        let typed = typed.trim().trim_matches(['"', '\'', '`', '<', '>']).trim();
        if typed.is_empty() {
            return self.connection.address.clone();
        }
        let whole = if typed.contains("://") {
            typed.to_owned()
        } else if !self.address_form.is_empty() && !typed.contains(['.', '/', ':']) {
            return self.address_form.replace("{}", typed);
        } else {
            let near = crate::net::is_local(&crate::net::host_of(&format!("http://{typed}")));
            format!("{}://{typed}", if near { "http" } else { "https" })
        };
        // The pages of a service often show the host alone, while its form says that a path follows.
        let path = |url: &str| url.split_once("://").and_then(|(_, rest)| rest.split_once('/')).map_or(String::new(), |(_, p)| p.trim_matches('/').to_owned());
        let (given, usual) = (path(&whole), path(&self.address_form));
        let whole = whole.trim_end_matches('/');
        if given.is_empty() && !usual.is_empty() && !crate::net::is_loopback(&crate::net::host_of(whole)) { format!("{whole}/{usual}") } else { whole.to_owned() }
    }
}

/// Every service a person can pick, in the order a list shows them.
pub fn presets() -> &'static [Preset] {
    static ALL: LazyLock<Vec<Preset>> = LazyLock::new(|| {
        // One entry with a mistake must not take the others with it.
        let list: Vec<Value> = serde_json::from_str(PRESETS).unwrap_or_default();
        list.into_iter().filter_map(|entry| serde_json::from_value(entry).ok()).collect()
    });
    &ALL
}

/// The preset of this name, in any letter case.
pub fn preset(name: &str) -> Option<&'static Preset> {
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    presets().iter().find(|p| plain(p.name()) == plain(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_is_whole() {
        let raw: Vec<Value> = serde_json::from_str(PRESETS).unwrap();
        assert_eq!(raw.len(), presets().len(), "an entry could not be read");
        for (entry, preset) in raw.iter().zip(presets()) {
            // A field with a typing mistake would be dropped without a word.
            let known = serde_json::to_value(preset).unwrap();
            for (key, value) in entry.as_object().unwrap() {
                assert!(!known[key].is_null(), "{}: {key} is not a field", preset.name());
                for inner in value.as_object().into_iter().flatten() {
                    assert_eq!(known[key][inner.0], *inner.1, "{}: {key}.{}", preset.name(), inner.0);
                }
            }
            let c = &preset.connection;
            assert!(c.model.is_empty(), "{}: no model is named here", preset.name());
            assert!(c.check_headers().is_ok() && !preset.about.is_empty(), "{}", preset.name());
            assert_eq!(c.address.is_empty() || c.url("").is_ok(), true, "{}: {}", preset.name(), c.address);
            match preset.group {
                Group::Cloud => {
                    assert!(preset.needs_key() && preset.key_page.starts_with("https://") && c.address.starts_with("https://"), "{}", preset.name());
                    assert!(!preset.free.text.is_empty() && preset.free.read_on.len() == 10, "{}", preset.name());
                }
                Group::ThisComputer => assert!(!preset.needs_key() && (c.local() || c.protocol == Protocol::VouyApp), "{}", preset.name()),
                Group::OwnAddress => assert!(preset.needs_address(), "{}", preset.name()),
            }
            let words = [&preset.about, &preset.note, &preset.free.text].map(String::as_str).join(" ");
            assert!(!words.contains(['\u{2014}', '\u{2013}', '!']), "{}: {words}", preset.name());
        }
    }

    #[test]
    fn an_address_is_made_whole() {
        let azure = preset("azure openai").unwrap();
        let whole = "https://my-films.openai.azure.com/openai/v1";
        for typed in ["my-films", " my-films ", "https://my-films.openai.azure.com/", "my-films.openai.azure.com", whole] {
            assert_eq!(azure.address(typed), whole, "{typed}");
        }
        let own = preset("Another address").unwrap();
        assert_eq!(own.address("models.example.com/v1"), "https://models.example.com/v1");
        assert_eq!(own.address("localhost:8080"), "http://localhost:8080");
        assert_eq!(own.address("192.168.1.20:8080/v1"), "http://192.168.1.20:8080/v1");
        assert_eq!(preset("groq").unwrap().address(""), "https://api.groq.com/openai/v1");
    }
}
