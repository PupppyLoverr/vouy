//! The part "Keys" of the settings (6.12): the key set, and every command with its key.

use std::collections::BTreeMap;

use gpui::{App, Context, Entity, FocusHandle, IntoElement, MouseButton, MouseDownEvent, Render, ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, div, prelude::*, px};

use crate::hand::place;
use crate::keymap::{self, PRESETS};
use crate::kit::{chapter, line};
use crate::prefs;
use crate::theme::{Sizes, Theme};
use crate::ui::{
    GRID, GridMove, GridOpen, InputEvent, Item, PickDown, PickEnter, Place, TextInput, Tone, button, choice, h, heading, icon_button, item, list_row, open_menu, placeholder,
    search_field, segmented, toast_with, v, virtual_list,
};
use crate::commands;

type Own = BTreeMap<String, Vec<String>>;

/// A key that somebody pressed for a command while others have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taken {
    /// As the tables write it.
    pub key: String,
    /// The commands that have it, by id.
    pub by: Vec<String>,
}

impl Taken {
    /// What the row says before anything is changed.
    pub fn words(&self, name: impl Fn(&str) -> String) -> String {
        let all: Vec<String> = self.by.iter().map(|id| name(id)).collect();
        format!("{} is the key of {}.", keymap::words(&self.key), all.join(" and "))
    }
}

/// What a key pressed for `id` leads to: nothing stands in its way, or others have it.
pub fn taken(id: &str, key: &str, users: Vec<String>) -> Option<Taken> {
    let by: Vec<String> = users.into_iter().filter(|u| u != id).collect();
    (!by.is_empty()).then(|| Taken { key: key.to_owned(), by })
}

/// Gives a command these keys. Another command to which the person gave one of them loses it.
pub fn give(own: &mut Own, id: &str, keys: Vec<String>) {
    for (_, list) in own.iter_mut().filter(|(o, _)| *o != id) {
        list.retain(|k| !keys.contains(k));
    }
    own.insert(id.to_owned(), keys);
}

/// The command that gets the next key.
struct Waiting {
    id: &'static str,
    taken: Option<Taken>,
    _keys: Subscription,
}

pub struct Keys {
    search: Entity<TextInput>,
    list: FocusHandle,
    scroll: UniformListScrollHandle,
    /// The command under the keyboard.
    at: Option<&'static str>,
    waiting: Option<Waiting>,
}

#[derive(Clone)]
enum Line {
    /// The air above a group. All rows of the list have one height.
    Air,
    Group(&'static str),
    Command { id: &'static str, name: &'static str, keys: Vec<String>, own: bool },
}

impl Line {
    fn id(&self) -> Option<&'static str> {
        match self {
            Line::Command { id, .. } => Some(id),
            Line::Air | Line::Group(_) => None,
        }
    }
}

impl Keys {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("Search keys", cx));
        cx.subscribe(&search, |s: &mut Self, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Changed) {
                (s.at, s.waiting) = (None, None);
                s.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
        })
        .detach();
        let list = cx.focus_handle();
        // A key that is pressed elsewhere is not the new key.
        cx.on_blur(&list, window, |s: &mut Self, _, cx| {
            s.waiting = None;
            cx.notify();
        })
        .detach();
        Self { search, list, scroll: UniformListScrollHandle::new(), at: None, waiting: None }
    }

    fn lines(&self, cx: &App) -> Vec<Line> {
        let query = self.search.read(cx).text().trim().to_lowercase();
        let own = &prefs::get(cx).keys;
        let mut groups: Vec<(&'static str, Vec<Line>)> = vec![];
        for c in commands::all(cx) {
            let keys = keymap::keys_of(c.id, cx);
            if !fits(&query, c.name, c.group, &keys) {
                continue;
            }
            let line = Line::Command { id: c.id, name: c.name, keys, own: own.contains_key(c.id) };
            match groups.iter_mut().find(|g| g.0 == c.group) {
                Some(g) => g.1.push(line),
                None => groups.push((c.group, vec![line])),
            }
        }
        groups.into_iter().flat_map(|(name, lines)| [Line::Air, Line::Group(name)].into_iter().chain(lines)).skip(1).collect()
    }

    fn go(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let lines = self.lines(cx);
        let ids: Vec<(usize, &'static str)> = lines.iter().enumerate().filter_map(|(i, l)| Some((i, l.id()?))).collect();
        if ids.is_empty() {
            return;
        }
        let now = ids.iter().position(|x| Some(x.1) == self.at);
        if now == Some(0) && by < 0 {
            return self.search.update(cx, |i, cx| i.focus_all(window, cx));
        }
        let to = now.map_or(0, |n| n.saturating_add_signed(by).min(ids.len() - 1));
        self.at = Some(ids[to].1);
        self.scroll.scroll_to_item(if to == 0 { 0 } else { ids[to].0 }, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Takes the next key for a command. While a taken key is asked about, Enter gives it and any other key is tried in
    /// its place.
    fn wait(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.list, cx);
        let me = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |e, _, cx| {
            cx.stop_propagation();
            let (key, name) = (keymap::from_keystroke(&e.keystroke), e.keystroke.key.clone());
            let held = e.keystroke.modifiers.modified();
            me.update(cx, |s, cx| {
                let asked = s.waiting.as_ref().is_some_and(|w| w.taken.is_some());
                match (name.as_str(), key) {
                    ("escape", _) if !held => s.waiting = None,
                    ("enter", _) if !held && asked => s.take(cx),
                    (_, Some(k)) => s.pressed(id, k, cx),
                    _ => {}
                }
                cx.notify();
            })
            .ok();
        });
        self.at = Some(id);
        self.waiting = Some(Waiting { id, taken: None, _keys: keys });
        cx.notify();
    }

    fn pressed(&mut self, id: &'static str, key: String, cx: &mut Context<Self>) {
        match taken(id, &key, keymap::users(&key, cx)) {
            Some(t) => {
                if let Some(w) = &mut self.waiting {
                    w.taken = Some(t);
                }
            }
            None => self.set(id, vec![key], cx),
        }
    }

    /// Gives the key that was asked about.
    fn take(&mut self, cx: &mut Context<Self>) {
        let Some(Waiting { id, taken: Some(t), .. }) = self.waiting.take() else { return };
        let before = prefs::get(cx).keys.clone();
        self.set(id, vec![t.key.clone()], cx);
        let left: Vec<String> = t.by.iter().filter(|c| keymap::keys_of(c, cx).is_empty()).map(|c| commands::name(c, cx).to_string()).collect();
        let mut text = format!("{} is now the key of {}.", keymap::words(&t.key), commands::name(id, cx));
        if !left.is_empty() {
            text += &format!(" {} has none.", left.join(" and "));
        }
        toast_with(Tone::Info, text, "Undo", move |_, cx| put_back(before.clone(), cx), cx);
    }

    fn set(&mut self, id: &'static str, keys: Vec<String>, cx: &mut Context<Self>) {
        self.waiting = None;
        prefs::set(cx, |p| give(&mut p.keys, id, keys));
        rebind(cx);
    }

    fn clear(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if keymap::keys_of(id, cx).is_empty() {
            return;
        }
        let before = prefs::get(cx).keys.clone();
        self.set(id, vec![], cx);
        toast_with(Tone::Info, format!("{} has no key now.", commands::name(id, cx)), "Undo", move |_, cx| put_back(before.clone(), cx), cx);
    }

    fn menu(&mut self, id: &'static str, own: bool, keys: bool, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (a, b, me) = (cx.entity(), cx.entity(), cx.entity());
        let items: Vec<Item> = vec![
            item("Change the key", move |window, cx| a.update(cx, |s, cx| s.wait(id, window, cx))).keys("Enter").into(),
            item("Take the key away", move |_, cx| b.update(cx, |s, cx| s.clear(id, cx)))
                .keys("Backspace")
                .off((!keys).then(|| "It has no key".into()))
                .into(),
            item("Back to the key of the set", move |_, cx| me.update(cx, |s, cx| s.restore(id, cx))).off((!own).then(|| "It is the key of the set".into())).into(),
        ];
        open_menu(Place::At(e.position), items, window, cx);
    }

    fn restore(&mut self, id: &'static str, cx: &mut Context<Self>) {
        prefs::set(cx, |p| _ = p.keys.remove(id));
        rebind(cx);
        cx.notify();
    }
}

/// Whether a command is found by its name, its group or its key, with or without a plus between the parts.
fn fits(query: &str, name: &str, group: &str, keys: &[String]) -> bool {
    let key = query.replace('+', " ");
    query.is_empty() || name.to_lowercase().contains(query) || group.to_lowercase().contains(query) || keys.iter().any(|k| keymap::words(k).to_lowercase() == key)
}

fn put_back(own: Own, cx: &mut App) {
    prefs::set(cx, |p| p.keys = own);
    rebind(cx);
}

fn rebind(cx: &mut App) {
    let (name, own) = (prefs::get(cx).shortcuts.clone(), prefs::get(cx).keys.clone());
    keymap::apply(&name, &own, cx);
    cx.refresh_windows();
}

impl Render for Keys {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = *Sizes::get(cx);
        let on = PRESETS.iter().position(|p| p.0 == prefs::get(cx).shortcuts).unwrap_or(0);
        let changed = !prefs::get(cx).keys.is_empty();
        let lines = self.lines(cx);
        let waiting = self.waiting.as_ref().map(|w| (w.id, w.taken.clone()));
        let at = self.at.filter(|_| self.list.is_focused(window) && window.last_input_was_keyboard());
        let me = cx.entity();
        let n = lines.len();
        let list = virtual_list("keys", n, &self.scroll, move |i, _, cx| match lines[i].clone() {
            Line::Air => h().h(s.h_row).into_any_element(),
            Line::Group(name) => h().h(s.h_row).px(px(12.)).items_end().pb(px(4.)).child(heading(name, cx)).into_any_element(),
            Line::Command { id, name, keys, own } => {
                let t = *Theme::get(cx);
                let (go, back, menu, give) = (me.clone(), me.clone(), me.clone(), me.clone());
                let has = !keys.is_empty();
                let says = |text: String, strong: bool| s.label.on(div()).flex_none().text_color(if strong { t.text } else { t.dim }).child(text);
                let end = match waiting.as_ref().filter(|w| w.0 == id).map(|w| w.1.as_ref()) {
                    Some(None) => says("Press the new key".into(), true).into_any_element(),
                    Some(Some(taken)) => h()
                        .gap(px(8.))
                        .child(says(taken.words(|c| commands::name(c, cx).to_string()), true))
                        .child(button("use", "Use it here").primary().key("Enter").on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            give.update(cx, |s, cx| s.take(cx));
                        }))
                        .into_any_element(),
                    None => h()
                        .gap(px(12.))
                        .when(own, |d| {
                            d.child(icon_button("restore", "restore").tip("Back to the key of the set").on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                back.update(cx, |s, cx| s.restore(id, cx));
                            }))
                        })
                        .children(keys.iter().map(|k| says(keymap::words(k), true)))
                        .when(!has, |d| d.child(says("No key".into(), false)))
                        .into_any_element(),
                };
                div()
                    .w_full()
                    .px(px(4.))
                    .on_mouse_down(MouseButton::Right, move |e, window, cx| menu.update(cx, |s, cx| s.menu(id, own, has, e, window, cx)))
                    .child(list_row(SharedString::from(id), name).trailing(end).cursor(at == Some(id)).on_click(move |_, window, cx| go.update(cx, |s, cx| s.wait(id, window, cx))))
                    .into_any_element()
            }
        });
        let sets = segmented("set", PRESETS.iter().map(|p| choice(p.1)).collect(), on, |i, _, cx| {
            prefs::set(cx, |p| p.shortcuts = PRESETS[i].0.into());
            rebind(cx);
        });
        let forget = button("forget", "Forget my changes").ghost().on_click(|_, _, cx| {
            let before = prefs::get(cx).keys.clone();
            put_back(Own::new(), cx);
            toast_with(Tone::Info, "Every command has the key of the set again.", "Undo", move |_, cx| put_back(before.clone(), cx), cx);
        });
        v().size_full()
            .child(chapter("Keys", true, cx))
            .child(line("Set", "", sets, cx).pb(px(8.)))
            .child(
                h().pb(px(8.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .key_context("Picker")
                            .on_action(cx.listener(|s, _: &PickDown, window, cx| {
                                window.focus(&s.list, cx);
                                s.at = None;
                                s.go(1, window, cx);
                            }))
                            .on_action(cx.listener(|s, _: &PickEnter, window, cx| {
                                window.focus(&s.list, cx);
                                s.at = None;
                                s.go(1, window, cx);
                            }))
                            .child(search_field(&self.search)),
                    )
                    .when(changed, |d| d.child(forget)),
            )
            .child(
                div()
                    .id("commands")
                    .role(gpui::Role::List)
                    .aria_label("Commands and their keys")
                    .flex_1()
                    .min_h_0()
                    // Room for the outline of the row under the keyboard, which the list would cut off.
                    .mx(px(-12.))
                    .key_context(if self.waiting.is_some() { place::NEW_KEY } else { GRID })
                    .track_focus(&self.list.clone().tab_index(0).tab_stop(true))
                    .on_action(cx.listener(|s, m: &GridMove, window, cx| s.go(m.0 + m.1, window, cx)))
                    .on_action(cx.listener(|s, _: &GridOpen, window, cx| {
                        if let Some(id) = s.at {
                            s.wait(id, window, cx);
                        }
                    }))
                    .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, _, cx| {
                        if let ("backspace" | "delete", Some(id)) = (e.keystroke.key.as_str(), s.at) {
                            s.clear(id, cx);
                        }
                    }))
                    .child(if n == 0 { placeholder("No command found. Try another word, or a key such as Ctrl Z.", None, cx).into_any_element() } else { list }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_is_taken_names_the_command_that_has_it_before_it_changes() {
        let name = |id: &str| commands::built_in().iter().find(|c| c.id == id).unwrap().name.to_owned();
        let keys = keymap::merged("vouy", &Own::new());
        let save = keys["file.save"][0].clone();
        let users: Vec<String> = keys.iter().filter(|k| k.1.contains(&save)).map(|k| k.0.clone()).collect();
        let t = taken("edit.copy", &save, users).expect("Save has it");
        assert_eq!(t.words(name), format!("{} is the key of Save.", keymap::words(&save)));
        assert_eq!(keymap::merged("vouy", &Own::new()), keys, "asking changes nothing");
        assert_eq!(taken("file.save", &save, vec!["file.save".into()]), None, "its own key is no question");
        assert_eq!(taken("edit.copy", "mod-alt-shift-f12", vec![]), None);
    }

    #[test]
    fn a_key_belongs_to_one_command() {
        let mut own = Own::new();
        give(&mut own, "edit.copy", vec!["mod-j".into()]);
        give(&mut own, "file.save", vec!["mod-j".into()]);
        assert!(own["edit.copy"].is_empty());
        let keys = keymap::merged("vouy", &own);
        let users: Vec<&String> = keys.iter().filter(|k| k.1.contains(&"mod-j".to_string())).map(|k| k.0).collect();
        assert_eq!(users, ["file.save"]);
    }

    #[test]
    fn commands_are_found_by_name_group_and_key() {
        let keys = ["mod-shift-s".to_string()];
        for q in ["", "sav", "file", "ctrl shift s", "ctrl+shift+s"] {
            assert!(fits(q, "Save as", "File", &keys), "{q}");
        }
        assert!(!fits("ctrl s", "Save as", "File", &keys));
    }
}
