//! Services that make media: their key and address, and whether they answer.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AnyElement, App, AppContext, Context, Entity, IntoElement, Render, Window, prelude::*, px};
use serde::{Deserialize, Serialize};
use vv_connect::providers::{Provider, ProviderInfo, Task};

use super::super::assistant::desk::{desk, now};
use super::{CHECKS, Sign, checks, line, makes_media, needs_key, note, opened, opens, state};
use crate::kit::says;
use crate::names::ago;
use crate::ui::{InputEvent, TextInput, button, field, h, spacer, v};
use crate::{agents, prefs};

/// How the last request to a service went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub time: u64,
    pub ok: bool,
    pub text: String,
}

/// What a service makes, in a few words.
pub fn makes(tasks: &[Task]) -> String {
    let has = |list: &[Task]| tasks.iter().any(|t| list.contains(t));
    let all = [
        (has(&[Task::TextToVideo, Task::ImageToVideo, Task::VideoToVideo]), "video"),
        (has(&[Task::TextToImage, Task::ImageToImage]), "pictures"),
        (has(&[Task::TextToSpeech]), "voices"),
        (has(&[Task::SoundEffect]), "sounds"),
        (has(&[Task::Music]), "music"),
        (has(&[Task::LipSync]), "lip sync"),
        (has(&[Task::Upscale]), "upscaling"),
        (has(&[Task::RemoveBackground]), "cut-outs"),
    ];
    let words: Vec<&str> = all.iter().filter(|a| a.0).map(|a| a.1).collect();
    let mut text = match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => (*last).to_owned(),
        None => "text".into(),
    };
    if let Some(first) = text.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    text
}

/// Where a service stands. Only a check that worked makes it connected.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    NoKey,
    /// There is a key, or an address, that nobody tried yet.
    Untried,
    Trying,
    Connected(u64),
    Failed(String),
}

pub fn standing(needs_key: bool, has_key: bool, trying: bool, check: Option<&Check>) -> Standing {
    match check {
        _ if trying => Standing::Trying,
        _ if needs_key && !has_key => Standing::NoKey,
        Some(c) if c.ok => Standing::Connected(c.time),
        Some(c) => Standing::Failed(c.text.clone()),
        None => Standing::Untried,
    }
}

/// The fields of one service.
struct Fields {
    key: Entity<TextInput>,
    address: Entity<TextInput>,
    workflow: Entity<TextInput>,
    /// What was saved when the fields were filled: address, workflow, and whether there is a key.
    known: Option<([String; 2], bool)>,
}

pub struct Services {
    /// Services never change while the app runs.
    list: Vec<(Arc<dyn Provider>, ProviderInfo)>,
    fields: HashMap<String, Fields>,
    open: Option<String>,
    trying: Vec<String>,
}

impl Services {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let desk = desk(cx);
        cx.observe(&desk, |_, _, cx| cx.notify()).detach();
        let tools = agents::app(cx);
        let list: Vec<_> = tools.providers.iter().map(|p| (p.clone(), p.info())).filter(|(_, i)| makes_media(&i.tasks)).collect();
        let store = tools.credentials.clone();
        let mut fields = HashMap::new();
        for (_, i) in &list {
            let input = |hint: &str, masked: bool, name: Option<&'static str>, cx: &mut Context<Self>| {
                let now = name.and_then(|n| store.setting(&i.id, n)).unwrap_or_default();
                let e = cx.new(|cx| {
                    let e = TextInput::new(hint.to_owned(), cx).with_text(now);
                    if masked { e.masked() } else { e }
                });
                let id = i.id.clone();
                cx.subscribe_in(&e, window, move |s: &mut Self, _, e: &InputEvent, _, cx| match e {
                    InputEvent::Submit(_) => s.save(&id, cx),
                    _ => cx.notify(),
                })
                .detach();
                e
            };
            let f = Fields {
                key: input("Paste the key here", true, None, cx),
                address: input(address_hint(&i.id), false, Some("base_url"), cx),
                workflow: input("Path of a workflow saved with Export (API)", false, Some("workflow"), cx),
                known: None,
            };
            fields.insert(i.id.clone(), f);
        }
        Self { list, fields, open: None, trying: vec![] }
    }

    fn info(&self, id: &str) -> Option<&ProviderInfo> {
        self.list.iter().find(|p| p.1.id == id).map(|p| &p.1)
    }

    /// Fills the fields of the open service again when something else was saved, for example on the same page in the settings.
    fn follow(&mut self, names: &[String], cx: &mut Context<Self>) {
        let store = agents::app(cx).credentials.clone();
        let Some((id, info)) = self.open.clone().and_then(|id| self.info(&id).cloned().map(|i| (id, i))) else { return };
        let Some(f) = self.fields.get_mut(&id) else { return };
        let saved = ["base_url", "workflow"].map(|n| store.setting(&id, n).unwrap_or_default());
        let now = (saved, names.contains(&info.credential));
        if f.known.as_ref() == Some(&now) {
            return;
        }
        for (input, text) in [&f.address, &f.workflow].into_iter().zip(&now.0) {
            if input.read(cx).text() != text {
                input.clone().update(cx, |i, cx| i.set_text(text.clone(), cx));
            }
        }
        let hint = if now.1 { "A key is saved. Paste another to replace it" } else { "Paste the key here" };
        f.key.clone().update(cx, |i, cx| i.set_placeholder(hint, cx));
        f.known = Some(now);
    }

    /// Keeps what was entered, and tries it.
    fn save(&mut self, id: &str, cx: &mut Context<Self>) {
        let store = agents::app(cx).credentials.clone();
        let (Some(f), Some(info)) = (self.fields.get(id), self.info(id).cloned()) else { return };
        let key = f.key.read(cx).text().trim().to_owned();
        if !key.is_empty() {
            if let Err(e) = store.set(&info.credential, &key) {
                return crate::commands::complain(format!("The key could not be saved: {e}"), cx);
            }
            // The key is never shown again, not even as stars.
            f.key.clone().update(cx, |i, cx| i.clear(cx));
        }
        let values = [
            ("base_url", &f.address, has_address(&info)),
            ("workflow", &f.workflow, id == "comfyui"),
        ];
        for (name, input, shown) in values {
            let text = input.read(cx).text().trim().to_owned();
            if shown && let Err(e) = store.set_setting(id, name, (!text.is_empty()).then_some(text.as_str())) {
                return crate::commands::complain(format!("The setting could not be saved: {e}"), cx);
            }
        }
        self.check(id, cx);
    }

    /// Something was entered that is not saved yet.
    fn is_changed(&self, id: &str, cx: &App) -> bool {
        let store = agents::app(cx).credentials.clone();
        let Some(f) = self.fields.get(id) else { return false };
        let differs = |name: &str, input: &Entity<TextInput>| store.setting(id, name).unwrap_or_default() != input.read(cx).text().trim();
        !f.key.read(cx).is_empty()
            || differs("base_url", &f.address)
            || differs("workflow", &f.workflow)
    }

    /// Makes a real request to the service.
    fn check(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(p) = self.list.iter().find(|p| p.1.id == id).map(|p| p.0.clone()) else { return };
        if self.trying.iter().any(|t| t == id) {
            return;
        }
        self.trying.push(id.to_owned());
        cx.notify();
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { p.check().map_err(|e| e.to_string()) }).await;
            // The result counts even when the page was closed in the meantime.
            cx.update(|cx| {
                let ok = result.is_ok();
                let text = result.unwrap_or_else(|e| e);
                let mut all = checks(cx);
                all.insert(id.clone(), Check { time: now(), ok, text });
                prefs::set(cx, |p| p.remember(CHECKS, all));
            });
            this.update(cx, |s, cx| {
                s.trying.retain(|t| *t != id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn forget(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(info) = self.info(id).cloned() else { return };
        let store = agents::app(cx).credentials.clone();
        if !info.credential.is_empty()
            && let Err(e) = store.remove(&info.credential)
        {
            return crate::commands::complain(format!("The key could not be removed: {e}"), cx);
        }
        for name in ["base_url", "workflow"] {
            store.set_setting(id, name, None).ok();
        }
        if let Some(f) = self.fields.get(id) {
            for i in [&f.key, &f.address, &f.workflow] {
                i.clone().update(cx, |i, cx| i.clear(cx));
            }
        }
        let mut all = checks(cx);
        all.remove(id);
        prefs::set(cx, |p| p.remember(CHECKS, all));
        cx.notify();
    }

    fn row(&self, info: &ProviderInfo, names: &[String], check: Option<&Check>, cx: &mut Context<Self>) -> AnyElement {
        let id = info.id.clone();
        let open = self.open.as_deref() == Some(&id);
        let needs_key = needs_key(info);
        let has_key = names.contains(&info.credential);
        let trying = self.trying.contains(&id);
        let standing = standing(needs_key, has_key, trying, check);
        // A service nobody has set up has nothing to say about a missing key.
        let bare = id == "compatible" && !has_key && agents::app(cx).credentials.setting(&id, "base_url").is_none();
        let (words, sign) = match &standing {
            _ if bare => ("No address", Sign::Quiet),
            Standing::NoKey => ("No key", Sign::Quiet),
            Standing::Untried if needs_key => ("Key not tried yet", Sign::Quiet),
            Standing::Untried => ("Not tried yet", Sign::Quiet),
            Standing::Trying => ("Trying", Sign::Quiet),
            Standing::Connected(_) => ("Connected", Sign::Good),
            Standing::Failed(_) => ("Does not answer", Sign::Wrong),
        };
        let fact = if info.local { format!("{}, on this computer", makes(&info.tasks)) } else { makes(&info.tasks) };
        let flip = id.clone();
        let head = opens(
            gpui::ElementId::Name(format!("service-{id}").into()),
            info.name.clone(),
            fact,
            open,
            state(words, sign, cx),
            cx.listener(move |s, _, _, cx| {
                s.open = if s.open.as_ref() == Some(&flip) { None } else { Some(flip.clone()) };
                cx.notify();
            }),
            cx,
        );
        let body = open.then(|| self.body(info, &standing, needs_key, has_key, cx));
        v().child(head).children(body).into_any_element()
    }

    fn body(&self, info: &ProviderInfo, standing: &Standing, needs_key: bool, has_key: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = info.id.clone();
        let f = &self.fields[&id];
        let takes_key = !info.credential.is_empty() && (needs_key || id == "compatible" || info.local);
        let changed = self.is_changed(&id, cx);
        let key_url = info.key_url.clone();
        let not_yet: crate::ui::Why = match standing {
            Standing::NoKey => Some("Give a key first".into()),
            Standing::Trying => Some("It is being tried now".into()),
            _ => (id == "compatible" && f.address.read(cx).is_empty()).then(|| "Enter the address first".into()),
        };
        let (save, check, forget) = (id.clone(), id.clone(), id.clone());
        let connected = matches!(standing, Standing::Connected(_));
        opened()
            .child(says(info.about.clone(), cx))
            .when(takes_key, |d| d.child(line(if needs_key { "Key" } else { "Key, if any" }, field(&f.key).icon("key"), cx)))
            .when(has_address(info), |d| d.child(line("Address", field(&f.address), cx)))
            .when(id == "comfyui", |d| d.child(line("Workflow", field(&f.workflow), cx)))
            .when_some(
                match standing {
                    Standing::Failed(text) => Some(note(Sign::Wrong, text.clone(), cx).into_any_element()),
                    Standing::Connected(time) => {
                        let text = checks(cx).get(&id).map(|c| c.text.clone()).unwrap_or_default();
                        Some(note(Sign::Good, format!("{text} Tried {}.", ago(*time, now()).to_lowercase()), cx).into_any_element())
                    }
                    _ => None,
                },
                |d, n| d.child(n),
            )
            .child(says(info.pricing.clone(), cx))
            .child(
                h().flex_wrap()
                    .gap(px(6.))
                    .when(changed, |d| d.child(button("save", "Save and try it").primary().on_click(cx.listener(move |s, _, _, cx| s.save(&save, cx)))))
                    .when(!changed, |d| {
                        d.child(
                            button("check", "Try it")
                                .off(not_yet)
                                .tip("Sends one small request to see if it answers")
                                .on_click(cx.listener(move |s, _, _, cx| s.check(&check, cx))),
                        )
                    })
                    .child(spacer())
                    .when(!key_url.is_empty(), |d| {
                        d.child(
                            button("where", if info.local { "Its page" } else { "Get a key" })
                                .icon("external-link")
                                .ghost()
                                .on_click(move |_, _, cx| cx.open_url(&key_url)),
                        )
                    })
                    .when(has_key || connected || changed && has_address(info), |d| {
                        d.child(
                            button("forget", "Forget")
                                .ghost()
                                .tip("Removes the key and the settings from this computer")
                                .on_click(cx.listener(move |s, _, _, cx| s.forget(&forget, cx))),
                        )
                    }),
            )
    }
}

fn has_address(i: &ProviderInfo) -> bool {
    i.local || i.id == "compatible"
}

fn address_hint(id: &str) -> &'static str {
    match id {
        "ollama" => "http://127.0.0.1:11434/v1",
        "lmstudio" => "http://127.0.0.1:1234/v1",
        "comfyui" => "http://127.0.0.1:8188",
        "webui" => "http://127.0.0.1:7860",
        _ => "https://example.com/v1",
    }
}

impl Render for Services {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = agents::app(cx).credentials.clone();
        let (names, all) = (store.names(), checks(cx));
        self.follow(&names, cx);
        let rows: Vec<AnyElement> = self.list.iter().map(|(_, i)| self.row(i, &names, all.get(&i.id), cx)).collect();
        v().children(rows)
            .when_some(store.problem(), |d, p| d.child(note(Sign::Wrong, p, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_check_that_worked_makes_a_service_connected() {
        let good = Check { time: 7, ok: true, text: "It answers.".into() };
        let bad = Check { time: 7, ok: false, text: "Wrong key.".into() };
        assert_eq!(standing(true, false, false, Some(&good)), Standing::NoKey, "the key is gone since");
        assert_eq!(standing(true, true, false, None), Standing::Untried);
        assert_eq!(standing(true, true, true, Some(&bad)), Standing::Trying);
        assert_eq!(standing(true, true, false, Some(&good)), Standing::Connected(7));
        assert_eq!(standing(false, false, false, Some(&bad)), Standing::Failed("Wrong key.".into()));
    }

    #[test]
    fn what_a_service_makes_is_said_in_words() {
        assert_eq!(makes(&[Task::TextToVideo, Task::ImageToVideo, Task::TextToImage]), "Video and pictures");
        assert_eq!(makes(&[Task::Music]), "Music");
        assert_eq!(makes(&[Task::TextToSpeech, Task::SoundEffect, Task::Music]), "Voices, sounds and music");
        assert_eq!(makes(&[Task::Chat]), "Text");
    }
}
