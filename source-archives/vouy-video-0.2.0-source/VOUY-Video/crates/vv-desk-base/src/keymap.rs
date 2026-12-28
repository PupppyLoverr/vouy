//! Keys. The four key sets live in `assets/shortcuts/*.json`: one file for each set, a list of command ids with their
//! keys. A set other than V-O-U-Y names only what differs. The person's own changes lie on top and are kept in the
//! settings. Section 10 of `docs/design.md` gives the rules and the complete list, `docs/shortcuts.md` is that list
//! as `scripts/shortcut-docs.py` writes it.
//!
//! A key is written as `mod-shift-k`, where `mod` is Ctrl, or Cmd on a Mac. Several steps are split by a space.

use std::collections::{BTreeMap, HashMap};

use gpui::{App, Global, SharedString};
use serde::Deserialize;

use crate::assets::Assets;
use crate::commands::{self, CommandDef, Do};

/// The key sets, in the order the design names them: file name and name.
pub const PRESETS: [(&str, &str); 4] = [("vouy", "V-O-U-Y"), ("finalcut", "Final Cut Pro"), ("premiere", "Premiere Pro"), ("resolve", "DaVinci Resolve")];

#[derive(Deserialize)]
struct Preset {
    keys: BTreeMap<String, Vec<String>>,
}

/// One key with the keys held down with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Combo {
    /// Ctrl, or Cmd on a Mac.
    pub main: bool,
    /// Ctrl on a Mac. The same as `main` elsewhere.
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

/// Reads `mod-shift-k`. `None` when a part is not known or the key is missing.
pub fn parse(text: &str) -> Option<Combo> {
    let mut c = Combo { main: false, ctrl: false, alt: false, shift: false, key: String::new() };
    let text = text.trim().to_lowercase();
    // The minus key itself: "-" or "mod--".
    let (parts, key) = match text.strip_suffix('-') {
        Some(rest) => (rest.strip_suffix('-').unwrap_or(rest), "-"),
        None => text.rsplit_once('-').unwrap_or(("", &text)),
    };
    for p in parts.split('-').filter(|p| !p.is_empty()) {
        match p {
            "mod" | "cmd" | "secondary" => c.main = true,
            "ctrl" => c.ctrl = true,
            "alt" | "opt" => c.alt = true,
            "shift" => c.shift = true,
            _ => return None,
        }
    }
    if !cfg!(target_os = "macos") {
        c.main |= c.ctrl;
        c.ctrl = false;
    }
    let known = ["space", "enter", "escape", "tab", "backspace", "delete", "insert", "home", "end", "pageup", "pagedown", "left", "right", "up", "down"];
    let f = key.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    if !(known.contains(&key) || f || key.chars().count() == 1) {
        return None;
    }
    c.key = key.to_string();
    Some(c)
}

impl Combo {
    /// The form GPUI reads.
    fn binding(&self) -> String {
        let mut s = String::new();
        for (on, name) in [(self.main, "secondary-"), (self.ctrl, "ctrl-"), (self.alt, "alt-"), (self.shift, "shift-")] {
            if on {
                s += name;
            }
        }
        s + &self.key
    }

    /// The form the tables use.
    pub fn written(&self) -> String {
        self.binding().replace("secondary", "mod")
    }

    /// The name of the key itself: "K", "Left", "Del".
    fn key_name(&self) -> String {
        match self.key.as_str() {
            "space" => "Space".into(),
            "enter" => "Enter".into(),
            "escape" => "Esc".into(),
            "tab" => "Tab".into(),
            "backspace" => "Backspace".into(),
            "delete" => "Del".into(),
            "insert" => "Ins".into(),
            "home" => "Home".into(),
            "end" => "End".into(),
            "pageup" => "Page Up".into(),
            "pagedown" => "Page Down".into(),
            "left" => "Left".into(),
            "right" => "Right".into(),
            "up" => "Up".into(),
            "down" => "Down".into(),
            k => k.to_uppercase(),
        }
    }

    // NEXT: this form goes with the page of keys of 0.1.0, the last that reads it. The design writes a key as `words`
    // does (9.4, 4.11).
    /// The form with a plus between the parts, and with the signs of the keys on a Mac.
    pub fn shown(&self) -> String {
        let mac = cfg!(target_os = "macos");
        let mut s = String::new();
        let names = if mac { ["\u{2303}", "\u{2325}", "\u{21e7}", "\u{2318}"] } else { ["Ctrl+", "Alt+", "Shift+", "Ctrl+"] };
        for (on, name) in [(self.ctrl, names[0]), (!mac && self.main, names[3]), (self.alt, names[1]), (self.shift, names[2]), (mac && self.main, names[3])] {
            if on {
                s += name;
            }
        }
        s + &self.key_name()
    }

    /// The form the design writes: the parts with a space between, "Ctrl Shift K". On a Mac Ctrl is Cmd, Alt is
    /// Option, and the Mac's own Ctrl is Control.
    pub fn words(&self) -> String {
        let mac = cfg!(target_os = "macos");
        let held = [(self.ctrl, "Control"), (self.main, if mac { "Cmd" } else { "Ctrl" }), (self.alt, if mac { "Option" } else { "Alt" }), (self.shift, "Shift")];
        let mut parts: Vec<String> = held.iter().filter(|h| h.0).map(|h| h.1.to_string()).collect();
        parts.push(self.key_name());
        parts.join(" ")
    }

    /// Whether the key alone would type something, so that it must rest while a text field is in use.
    fn types(&self) -> bool {
        let f = self.key.len() > 1 && self.key.starts_with('f') && self.key[1..].parse::<u8>().is_ok();
        !(self.main || self.ctrl || self.alt || f)
    }
}

/// `mod-k mod-s` as `Ctrl+K Ctrl+S`.
pub fn shown(keys: &str) -> String {
    keys.split(' ').filter_map(parse).map(|c| c.shown()).collect::<Vec<_>>().join(" ")
}

/// `mod-shift-k` as `Ctrl Shift K`, the way keys are written.
pub fn words(keys: &str) -> String {
    keys.split(' ').filter_map(parse).map(|c| c.words()).collect::<Vec<_>>().join(" ")
}

/// The keys of every command, as they are now.
#[derive(Default)]
pub struct Keymap {
    keys: HashMap<String, Vec<String>>,
}

impl Global for Keymap {}

/// Reads one of the key sets.
pub fn preset(name: &str) -> BTreeMap<String, Vec<String>> {
    Assets::get(&format!("shortcuts/{name}.json")).and_then(|f| serde_json::from_slice::<Preset>(&f.data).ok()).map(|p| p.keys).unwrap_or_default()
}

/// The key set with the person's changes on top. A set names only what differs from the V-O-U-Y set, and a key it
/// gives to one command is taken from any other command.
pub fn merged(name: &str, own: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, Vec<String>> {
    let mut keys = preset("vouy");
    if name != "vouy" {
        let theirs = preset(name);
        // A key that the preset gives to one command must not stay on another one from the base table.
        let taken: Vec<Combo> = theirs.values().flatten().filter_map(|k| parse(k)).collect();
        for (id, list) in &mut keys {
            if !theirs.contains_key(id) {
                list.retain(|k| parse(k).is_none_or(|c| !taken.contains(&c)));
            }
        }
        keys.extend(theirs);
    }
    // A key the person gave a command that is one with another now belongs to that one.
    let own: BTreeMap<String, Vec<String>> = own.iter().map(|(id, list)| (commands::canonical(id).to_string(), list.clone())).collect();
    let taken: Vec<Combo> = own.values().flatten().filter_map(|k| parse(k)).collect();
    for (id, list) in &mut keys {
        if !own.contains_key(id) {
            list.retain(|k| parse(k).is_none_or(|c| !taken.contains(&c)));
        }
    }
    keys.extend(own);
    keys
}

/// The commands whose keys work in the settings too. The film is not in sight there, so nothing may cut it.
const IN_SETTINGS: [&str; 6] = ["app.settings", "app.quit", "file.save", "help.shortcuts", "view.palette", "workspace.edit"];

/// Where a key runs its command. A key that types or moves in a text rests while a text field has the keyboard.
fn context(first: &Combo, id: &str) -> &'static str {
    match (first.types(), IN_SETTINGS.contains(&id)) {
        (true, true) => "App && !TextInput && !Modal",
        (true, false) => "App && !TextInput && !Modal && !Settings",
        (false, true) => "App && !Modal",
        (false, false) => "App && !Modal && !Settings",
    }
}

/// Binds everything anew. Call it at the start and after the key set or a key changed.
pub fn apply(name: &str, own: &BTreeMap<String, Vec<String>>, cx: &mut App) {
    let keys = merged(name, own);
    cx.clear_key_bindings();
    let mut bindings = vec![];
    for (id, list) in &keys {
        let Some(id) = commands::known(id, cx) else { continue };
        for k in list {
            let steps: Vec<Combo> = k.split(' ').filter_map(parse).collect();
            let Some(first) = steps.first() else { continue };
            let context = context(first, id);
            let text = steps.iter().map(Combo::binding).collect::<Vec<_>>().join(" ");
            bindings.extend(crate::ui::try_bind(&text, Do(id), Some(context), cx));
        }
    }
    cx.bind_keys(bindings);
    crate::ui::bind_keys(cx);
    cx.set_global(Keymap { keys: keys.into_iter().collect() });
}

/// All keys of a command, as written in the tables.
pub fn keys_of(command: &str, cx: &App) -> Vec<String> {
    cx.try_global::<Keymap>().and_then(|k| k.keys.get(commands::canonical(command)).cloned()).unwrap_or_default()
}

/// The first key of a command, as people read it.
pub fn label(command: &str, cx: &App) -> Option<SharedString> {
    cx.try_global::<Keymap>()?.keys.get(commands::canonical(command))?.first().map(|k| words(k).into())
}

/// Whether the first key of a command types something, so that it rests while the caret is in a field.
pub fn types(command: &str, cx: &App) -> bool {
    keys_of(command, cx).first().is_some_and(|k| key_types(k))
}

/// The same for a key as the tables write it: "shift-k" types, "mod-k" does not.
pub fn key_types(key: &str) -> bool {
    key.split(' ').next().and_then(parse).is_some_and(|c| c.types())
}

/// One line of the complete list of keys (10.4): a command, its keys in the V-O-U-Y set, and its keys in each other
/// set where they are other keys. All as they are written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub id: &'static str,
    pub name: &'static str,
    pub heading: &'static str,
    pub keys: String,
    /// In the order of [`PRESETS`] after the first. Empty where the set has the same keys, or none.
    pub others: [String; 3],
}

/// The complete list of keys of these commands: one line for each that has a key in at least one set.
pub fn lines(commands: &[CommandDef]) -> Vec<Line> {
    let sets = PRESETS.map(|(name, _)| merged(name, &BTreeMap::new()));
    let written = |set: &BTreeMap<String, Vec<String>>, id: &str| set.get(id).map(|keys| keys.iter().map(|k| words(k)).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    let mut out = vec![];
    for c in commands {
        let [keys, others @ ..] = [0, 1, 2, 3].map(|i| written(&sets[i], c.id));
        if !keys.is_empty() || others.iter().any(|o| !o.is_empty()) {
            let others = others.map(|o| if o == keys { String::new() } else { o });
            out.push(Line { id: c.id, name: c.name, heading: c.group, keys, others });
        }
    }
    out
}

/// The commands that already use a key.
pub fn users(key: &str, cx: &App) -> Vec<String> {
    let Some(want) = parse(key) else { return vec![] };
    let Some(map) = cx.try_global::<Keymap>() else { return vec![] };
    let mut v: Vec<String> = map.keys.iter().filter(|(_, l)| l.iter().any(|k| parse(k).as_ref() == Some(&want))).map(|(id, _)| id.clone()).collect();
    v.sort();
    v
}

/// The written form of a key the user pressed. `None` for a key that is only held, such as Shift.
pub fn from_keystroke(k: &gpui::Keystroke) -> Option<String> {
    let m = &k.modifiers;
    let mac = cfg!(target_os = "macos");
    let c = Combo { main: if mac { m.platform } else { m.control }, ctrl: mac && m.control, alt: m.alt, shift: m.shift, key: k.key.clone() };
    parse(&c.written()).map(|c| c.written())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_written() {
        let c = parse("mod-shift-k").unwrap();
        assert!(c.main && c.shift && !c.alt);
        assert_eq!((c.key.as_str(), c.written().as_str()), ("k", "mod-shift-k"));
        assert_eq!(parse("-").unwrap().key, "-");
        assert_eq!(parse("mod--").unwrap().written(), "mod--");
        assert_eq!(parse("Shift-F9").unwrap().key, "f9");
        assert_eq!(parse("hyper-a"), None);
        assert_eq!(parse("shift-nokey"), None);
        assert_eq!(parse("f99"), None);
        if !cfg!(target_os = "macos") {
            assert_eq!(parse("ctrl-k"), parse("mod-k"), "both are Ctrl here");
            assert_eq!(shown("mod-shift-k"), "Ctrl+Shift+K");
            assert_eq!(shown("mod-k left"), "Ctrl+K Left");
        }
    }

    #[test]
    fn keys_are_written_with_spaces_between_their_parts() {
        let mac = cfg!(target_os = "macos");
        assert_eq!(words("mod-shift-h"), if mac { "Cmd Shift H" } else { "Ctrl Shift H" });
        assert_eq!(words("alt-1"), if mac { "Option 1" } else { "Alt 1" });
        assert_eq!((words("shift-f4").as_str(), words("`").as_str(), words("shift-delete").as_str()), ("Shift F4", "`", "Shift Del"));
        assert_eq!((words("left").as_str(), words("shift-up").as_str(), words("space").as_str()), ("Left", "Shift Up", "Space"));
        if !mac {
            assert_eq!((words("mod--").as_str(), words("mod-alt-=").as_str(), words("mod-,").as_str()), ("Ctrl -", "Ctrl Alt =", "Ctrl ,"));
        }
    }

    /// The keys that section 10.2 adds or changes, each with its command, as the V-O-U-Y set has them.
    const NEW_KEYS: &[(&str, &str)] = &[
        ("shift-h", "ai.hand"),
        ("p", "ai.pause"),
        ("/", "ai.note"),
        ("alt-enter", "ai.yes"),
        ("alt-shift-enter", "ai.no"),
        ("mod-shift-h", "assistant.activity"),
        ("mod-shift-j", "assistant.activity"),
        ("shift-space", "since.play"),
        ("shift-u", "since.undo"),
        ("shift-q", "since.ask"),
        ("shift-s", "view.whole_film"),
        ("mod-1", "list.footage"),
        ("mod-2", "list.titles"),
        ("mod-3", "list.effects"),
        ("mod-4", "list.sound"),
        ("mod-5", "list.captions"),
        ("mod-alt-s", "list.captions"),
        ("mod-6", "list.looks"),
        ("mod-7", "list.notes"),
        ("mod-0", "side.right"),
        ("mod-8", "open.library"),
        ("`", "view.maximise"),
        ("f3", "open.words"),
        ("mod-alt-t", "open.words"),
        ("f4", "open.settings"),
        ("shift-f4", "open.effects"),
        ("f5", "workspace.edit"),
        ("f6", "workspace.colour"),
        ("f7", "workspace.sound"),
        ("f8", "workspace.motion"),
        ("f9", "workspace.deliver"),
        ("mod-e", "file.export"),
        ("f11", "open.masks"),
        ("shift-c", "open.cameras"),
        ("alt-1", "angle.change_1"),
        ("alt-2", "angle.change_2"),
        ("alt-3", "angle.change_3"),
        ("alt-4", "angle.change_4"),
        ("alt-5", "angle.change_5"),
        ("alt-6", "angle.change_6"),
        ("alt-7", "angle.change_7"),
        ("alt-8", "angle.change_8"),
        ("alt-9", "angle.change_9"),
        ("shift-d", "colour.bypass"),
        ("shift-w", "colour.compare"),
        ("mod-left", "group.fold"),
        ("mod-right", "group.open"),
        ("mod-shift-left", "group.fold_all"),
        ("mod-shift-right", "group.open_all"),
        ("mod-shift-r", "sound.record"),
        ("mod-alt-r", "sound.record_now"),
        ("[", "keys.previous"),
        ("alt-,", "keys.previous"),
        ("]", "keys.next"),
        ("alt-.", "keys.next"),
    ];

    /// Where 10.2 says that a set has another key for one of those commands: set, command, the V-O-U-Y key, its key.
    const OTHER_KEYS: &[(&str, &str, &str, &str)] = &[
        ("resolve", "workspace.edit", "f5", "shift-4"),
        ("resolve", "workspace.colour", "f6", "shift-6"),
        ("resolve", "workspace.sound", "f7", "shift-7"),
        ("resolve", "workspace.motion", "f8", "shift-5"),
        ("resolve", "workspace.deliver", "f9", "shift-8"),
        ("premiere", "file.export", "mod-e", "mod-m"),
    ];

    #[test]
    fn in_every_set_a_key_has_one_command_and_no_new_key_is_taken_away() {
        for (name, _) in PRESETS {
            let keys = merged(name, &BTreeMap::new());
            let mut seen: HashMap<Vec<Combo>, &String> = HashMap::new();
            for (id, list) in &keys {
                for k in list {
                    let steps: Vec<Combo> = k.split(' ').map(|step| parse(step).unwrap_or_else(|| panic!("{name}: '{k}' of {id} is not a key"))).collect();
                    if let Some(other) = seen.insert(steps, id) {
                        panic!("{name}: '{k}' is on both {other} and {id}");
                    }
                }
            }
            for (key, id) in NEW_KEYS {
                let key = OTHER_KEYS.iter().find(|o| o.0 == name && o.1 == *id && o.2 == *key).map_or(*key, |o| o.3);
                let has = keys.get(*id).is_some_and(|list| list.iter().any(|k| parse(k) == parse(key)));
                assert!(has, "{name}: {id} has lost '{key}', a key of section 10.2");
            }
            // Ctrl Alt L stays a second key of the library in the V-O-U-Y set only: the other sets link clips with it.
            assert_eq!(keys["open.library"].contains(&"mod-alt-l".to_string()), name == "vouy", "{name}");
        }
        let design = include_str!("../../../docs/design.md");
        let table: Vec<&str> = design.lines().skip_while(|l| !l.starts_with("### 10.2")).skip(1).take_while(|l| !l.starts_with("### ")).filter(|l| l.starts_with("| ")).collect();
        assert_eq!(table.len(), 28, "section 10.2 has other rows now: look through NEW_KEYS");
        // Every key the rows name is one of the table above. A row writes a run as "Ctrl 1 to Ctrl 7".
        for row in table.iter().skip(1).filter(|_| !cfg!(target_os = "macos")) {
            let cell = row.trim_matches('|').split('|').next().unwrap_or_default().replace(" to ", ", ").replace(" and ", ", ").replace('`', "");
            for key in cell.split(", ").map(str::trim).filter(|k| !k.is_empty()) {
                assert!(NEW_KEYS.iter().any(|k| words(k.0) == key), "the key {key} of section 10.2 is not in NEW_KEYS");
            }
        }
    }

    #[test]
    fn the_sets_are_as_large_as_the_design_counts_them() {
        let with_keys = |name: &str| merged(name, &BTreeMap::new()).values().filter(|k| !k.is_empty()).count();
        assert_eq!(PRESETS.map(|p| p.1), ["V-O-U-Y", "Final Cut Pro", "Premiere Pro", "DaVinci Resolve"]);
        assert_eq!(PRESETS.map(|p| with_keys(p.0)), [202, 199, 197, 199]);
        let design = include_str!("../../../docs/design.md");
        assert!(design.contains("(V-O-U-Y 202 commands with keys, Final Cut Pro 199, Premiere Pro\n197, DaVinci Resolve 199)"), "section 10.2 counts them otherwise now");
    }

    #[test]
    fn the_rules_of_the_keys_hold() {
        let keys = preset("vouy");
        let all = commands::built_in();
        let on = |key: &str| keys.iter().filter(|(_, list)| list.iter().any(|k| parse(k) == parse(key))).map(|(id, _)| id.as_str()).collect::<Vec<_>>();
        let name = |id: &str| all.iter().find(|c| c.id == id).map(|c| c.name);
        // One key, one meaning (10.1), and the keys the lead named.
        assert_eq!((on("shift-z"), name("timeline.fit")), (vec!["timeline.fit"], Some("Fit the timeline")));
        assert_eq!((on("shift-s"), name("view.whole_film")), (vec!["view.whole_film"], Some("The whole film")));
        assert_eq!((on("shift-c"), name("open.cameras")), (vec!["open.cameras"], Some("Cameras")));
        assert_eq!((on("f5"), name("workspace.edit")), (vec!["workspace.edit"], Some("Back to the timeline")));
        assert_eq!((on("backspace"), on("delete")), (vec!["edit.delete"], vec!["edit.delete"]));
        // F1 and F10 are bound to nothing, F12 keeps its command, and new things leave H and the digits alone.
        assert!(on("f1").is_empty() && on("f10").is_empty() && on("escape").is_empty());
        assert_eq!((on("f12"), on("h"), on("1"), on("7")), (vec!["clip.on_top"], vec!["tool.hand"], vec!["angle.1"], vec!["angle.7"]));
        // No set names a command twice: the second line would silently be the one that counts.
        for (set, _) in PRESETS {
            let file = Assets::get(&format!("shortcuts/{set}.json")).expect("the set is there");
            let text = String::from_utf8_lossy(&file.data);
            assert_eq!(text.matches("\": [").count(), preset(set).len(), "{set}.json names a command twice, or is not written one command to a line");
        }
        // A set names only what differs from V-O-U-Y.
        for (set, _) in PRESETS.iter().skip(1) {
            for (id, list) in preset(set) {
                assert!(keys.get(&id) != Some(&list) || merged(set, &BTreeMap::new())[&id] == list, "{set}: {id}");
            }
        }
    }

    #[test]
    fn a_command_that_became_one_with_another_keeps_the_keys_of_both() {
        assert_eq!(preset("vouy")["keys.previous"], ["[", "alt-,"]);
        assert_eq!(preset("vouy")["keys.next"], ["]", "alt-."]);
        for (name, _) in PRESETS {
            assert!(!preset(name).keys().any(|id| commands::canonical(id) != id), "{name} names a command that is another one now");
        }
        // A key the person once gave the old command goes to the one that stays.
        let own = BTreeMap::from([("inspector.key_before".to_string(), vec!["mod-alt-9".to_string()])]);
        let keys = merged("vouy", &own);
        assert_eq!(keys["keys.previous"], ["mod-alt-9"]);
        assert!(!keys.contains_key("inspector.key_before"));
    }

    #[test]
    fn the_list_of_keys_has_a_line_for_each_command_with_a_key() {
        let all = commands::built_in();
        let list = lines(&all);
        let of = |id: &str| list.iter().find(|l| l.id == id).map(|l| (l.name, l.keys.as_str(), l.others.clone()));
        let none = String::new;
        if !cfg!(target_os = "macos") {
            assert_eq!(of("file.new"), Some(("New empty film", "Ctrl N", ["Ctrl Alt N".to_string(), "Ctrl Alt N".into(), "Ctrl Alt N".into()])));
            assert_eq!(of("workspace.edit"), Some(("Back to the timeline", "F5", [none(), none(), "Shift 4".into()])));
            assert_eq!(of("open.library"), Some(("Library", "Ctrl 8, Ctrl Alt L", ["Ctrl 8".to_string(), "Ctrl 8".into(), "Ctrl 8".into()])));
            assert_eq!(of("edit.delete"), Some(("Delete", "Del, Backspace", [none(), none(), none()])));
        }
        assert_eq!(of("file.import_timeline"), None, "it has no key");
        assert!(list.len() > 150 && list.iter().all(|l| !l.keys.is_empty()), "{}", list.len());
    }

    #[test]
    fn the_manual_names_the_keys_of_the_tools() {
        let keys = preset("vouy");
        let manual = include_str!("../../../docs/manual.md");
        assert!(manual.contains("F5 always brings the timeline back") && keys["workspace.edit"][0] == "f5");
        let tools = [
            ("All settings", "open.settings"),
            ("Effects", "open.effects"),
            ("Colour", "workspace.colour"),
            ("Sound", "workspace.sound"),
            ("Movement", "workspace.motion"),
            ("Words", "open.words"),
            ("Masks and tracking", "open.masks"),
            ("Cameras", "open.cameras"),
            ("Library", "open.library"),
            ("Export", "workspace.deliver"),
        ];
        for (name, id) in tools {
            let row = manual.lines().find(|l| l.starts_with(&format!("| {name} |"))).unwrap_or_else(|| panic!("the manual has no row for {name}"));
            let works: Vec<String> = keys[id].iter().map(|k| words(k).replace(' ', "+")).collect();
            assert!(works.iter().any(|k| row.contains(&format!("| {k} "))), "{row} against {works:?}");
        }
    }

    #[test]
    fn only_plain_keys_rest_while_typing() {
        let t = |k| parse(k).unwrap().types();
        assert!(t("k") && t("shift-delete") && t("space") && t("left"));
        assert!(!t("mod-k") && !t("alt-left") && !t("f9") && !t("shift-f12"));
        assert!(t("f"), "F the letter is not a function key");
    }

    #[test]
    fn no_key_set_runs_a_shortcut_for_a_key_that_types() {
        for (name, _) in PRESETS {
            for (id, list) in merged(name, &BTreeMap::new()) {
                for first in list.iter().filter_map(|k| k.split(' ').next().and_then(parse)) {
                    let held = first.main || first.ctrl || first.alt;
                    let function = first.key.len() > 1 && first.key.starts_with('f') && first.key[1..].chars().all(|c| c.is_ascii_digit());
                    if !held && !function {
                        assert!(context(&first, &id).contains("!TextInput"), "{name}: {id} on '{}' would run while a title is typed", first.written());
                    }
                }
            }
        }
        // "A day in class" typed into a new title: none of its keys may reach a command.
        for key in ["a", "d", "y", "i", "n", "c", "l", "s", "space", "shift-a", "1", "9"] {
            assert!(context(&parse(key).unwrap(), "").contains("!TextInput"), "{key}");
        }
    }

    #[test]
    fn own_keys_win_and_free_the_key_elsewhere() {
        let own = BTreeMap::from([("edit.undo".to_string(), vec!["s".to_string()])]);
        let keys = merged("vouy", &own);
        assert_eq!(keys["edit.undo"], ["s"]);
        assert!(!keys["timeline.snap"].contains(&"s".to_string()));
    }

    #[test]
    fn a_pressed_key_becomes_a_written_one() {
        let k = |t| from_keystroke(&gpui::Keystroke::parse(t).unwrap());
        assert_eq!(k("ctrl-shift-k").as_deref(), if cfg!(target_os = "macos") { Some("ctrl-shift-k") } else { Some("mod-shift-k") });
        assert_eq!(k("shift"), None);
    }
}
