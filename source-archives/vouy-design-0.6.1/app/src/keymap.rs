//! Shortcuts that can be changed: a preset, and the keys a person chose on top of it.

use std::collections::BTreeMap;

use gpui::{App, Context, Keystroke, Window};
use vouy_design_core::prefs::Prefs;

use crate::commands::{self, Cmd};
use crate::overlays::dialogs::Dialog;
use crate::workspace::Workspace;

/// The keys of a keystroke the way the table writes them, or `None` for a modifier alone.
pub fn spec_of(k: &Keystroke) -> Option<String> {
    if matches!(k.key.as_str(), "" | "shift" | "control" | "ctrl" | "alt" | "platform" | "cmd" | "super" | "function" | "fn") {
        return None;
    }
    let mac = cfg!(target_os = "macos");
    let m = &k.modifiers;
    let main = if mac { m.platform } else { m.control || m.platform };
    let mut out = String::new();
    for (on, name) in [(main, "mod-"), (mac && m.control, "ctrl-"), (m.alt, "alt-"), (m.shift, "shift-")] {
        if on {
            out.push_str(name);
        }
    }
    Some(out + &k.key)
}

/// Binds every key again after the shortcuts changed.
fn apply(prefs: &Prefs, cx: &mut App) {
    commands::set_keymap(prefs.figma_keys, &prefs.shortcuts);
    cx.clear_key_bindings();
    crate::ui::field::bind_keys(cx);
    commands::bind_keys(cx);
}

impl Workspace {
    /// Takes the next keys for a command. Escape leaves it as it was, Backspace takes its keys away.
    pub fn record_keys(&mut self, cmd: Cmd, window: &mut Window, cx: &mut Context<Self>) {
        let (weak, here) = (cx.weak_entity(), window.window_handle());
        let watch = cx.intercept_keystrokes(move |e, window, cx| {
            if window.window_handle() != here {
                return;
            }
            let k = &e.keystroke;
            let Some(spec) = spec_of(k) else { return };
            let _ = weak.update(cx, |this, cx| {
                // The subscription ends after this call, not in the middle of it.
                let old = this.recording.take();
                cx.defer(|_| drop(old));
                // The list was closed with the pointer, so the keys are not for it.
                if !matches!(this.dialog, Some(Dialog::Shortcuts)) {
                    return;
                }
                cx.stop_propagation();
                let plain = !k.modifiers.modified();
                match k.key.as_str() {
                    "escape" if plain => cx.notify(),
                    "backspace" | "delete" if plain => this.set_shortcut(cmd, Some(String::new()), cx),
                    _ => this.set_shortcut(cmd, Some(spec), cx),
                }
            });
        });
        self.recording = Some((cmd, watch));
        cx.notify();
    }

    fn change_keys(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Prefs)) {
        let disk = Prefs::load();
        (self.prefs.figma_keys, self.prefs.shortcuts) = (disk.figma_keys, disk.shortcuts);
        f(&mut self.prefs);
        apply(&self.prefs, cx);
        self.save_prefs_as_they_are(cx);
        cx.notify();
    }

    /// Gives a command other keys, or those of the preset again with `None`. Another command that
    /// had the same keys in the same place loses them, and is named.
    pub fn set_shortcut(&mut self, cmd: Cmd, spec: Option<String>, cx: &mut Context<Self>) {
        let mut lost = Vec::new();
        self.change_keys(cx, |p| {
            let mut map: BTreeMap<String, String> = std::mem::take(&mut p.shortcuts);
            match spec {
                Some(spec) => {
                    if !spec.is_empty() {
                        commands::set_keymap(p.figma_keys, &map);
                        for other in commands::holders(cmd, &spec) {
                            map.insert(other.label().to_string(), String::new());
                            lost.push(other.label());
                        }
                    }
                    map.insert(cmd.label().to_string(), spec);
                }
                None => {
                    map.remove(cmd.label());
                }
            }
            p.shortcuts = map;
        });
        if !lost.is_empty() {
            self.say(format!("\"{}\" has no shortcut now.", lost.join("\", \"")), false, cx);
        }
    }

    /// Switches between the own shortcuts and those of Figma. Changes made by hand are dropped.
    pub fn use_preset(&mut self, figma: bool, cx: &mut Context<Self>) {
        self.change_keys(cx, |p| {
            p.figma_keys = figma;
            p.shortcuts.clear();
        });
    }
}
