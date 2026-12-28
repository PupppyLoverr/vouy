//! The regions of the window and their sizes (`regions`, section 3.2 of `docs/design.md`), and what the frame
//! holds by name: the seven lists of the left side, the tools, and the commands and keys that open them.

pub use crate::layout::{FrameState, Rect, Regions, TwoFrame, regions};

use std::collections::BTreeMap;

use gpui::{App, Window};

use crate::commands::{CommandDef, command};
use crate::registry::{self, Registry, Selected};
use crate::state::{Page, app};
use crate::{keymap, prefs};

/// One of the seven lists of the left side (3.6).
pub struct List {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    /// The command that opens and closes it.
    pub command: &'static str,
    /// What it says while it holds nothing.
    pub empty: &'static str,
}

pub const LISTS: [List; 7] = [
    List { id: "footage", name: "Footage", icon: "photo-video", command: "list.footage", empty: "The files of the film will be listed here." },
    List { id: "titles", name: "Titles", icon: "typography", command: "list.titles", empty: "Titles and templates will be listed here." },
    List { id: "effects", name: "Effects", icon: "effects", command: "list.effects", empty: "Effects, transitions and moves will be listed here." },
    List { id: "sound", name: "Sound", icon: "waveform", command: "list.sound", empty: "The music and the sounds of the film will be listed here." },
    List { id: "captions", name: "Captions", icon: "subtitles", command: "list.captions", empty: "Styles of captions will be listed here." },
    List { id: "looks", name: "Looks", icon: "color-swatch", command: "list.looks", empty: "Looks will be listed here." },
    List { id: "notes", name: "Notes", icon: "flag", command: "list.notes", empty: "Markers and notes will be listed here, in the order of time." },
];

pub fn list(id: &str) -> Option<&'static List> {
    LISTS.iter().find(|l| l.id == id)
}

/// Where a tool has its row at the end of the right side (3.8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// "All settings", the first row.
    First,
    /// One of the five that never change their order.
    Always,
    /// Only for a caption, or only for a camera clip, before the five.
    For(Selected),
    /// Reached by its key, the menu and the field.
    None,
}

/// A tool that takes the place of the timeline (6.0).
pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    /// The command that opens and closes it.
    pub command: &'static str,
    pub row: Row,
}

/// In the order of their rows in the right side.
pub const TOOLS: [Tool; 10] = [
    Tool { id: "settings", name: "All settings", command: "open.settings", row: Row::First },
    Tool { id: "words", name: "Words", command: "open.words", row: Row::For(Selected::Caption) },
    Tool { id: "cameras", name: "Cameras", command: "open.cameras", row: Row::For(Selected::Camera) },
    Tool { id: "colour", name: "Colour", command: "workspace.colour", row: Row::Always },
    Tool { id: "sound", name: "Sound", command: "workspace.sound", row: Row::Always },
    Tool { id: "movement", name: "Movement", command: "workspace.motion", row: Row::Always },
    Tool { id: "masks", name: "Masks and tracking", command: "open.masks", row: Row::Always },
    Tool { id: "effects", name: "Effects", command: "open.effects", row: Row::Always },
    Tool { id: "export", name: "Export", command: "workspace.deliver", row: Row::None },
    Tool { id: "library", name: "Library", command: "open.library", row: Row::None },
];

pub fn tool(id: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.id == id)
}

/// The command "Back to the timeline".
pub const BACK: &str = "workspace.edit";
pub const LARGE: &str = "view.maximise";
pub const LEFT: &str = "side.left";
pub const RIGHT: &str = "side.right";
pub const WHOLE_FILM: &str = "view.whole_film";

// NEXT: these keys belong in `assets/shortcuts/vouy.json`. Until they are there the frame adds them at the start.
/// The keys the design gives the commands of the frame that are new (10.2).
pub const KEYS: [(&str, &str); 15] = [
    ("list.footage", "mod-1"),
    ("list.titles", "mod-2"),
    ("list.effects", "mod-3"),
    ("list.sound", "mod-4"),
    ("list.captions", "mod-5"),
    ("list.looks", "mod-6"),
    ("list.notes", "mod-7"),
    (RIGHT, "mod-0"),
    ("open.library", "mod-8"),
    ("open.words", "f3"),
    ("open.settings", "f4"),
    ("open.effects", "shift-f4"),
    ("open.masks", "f11"),
    ("open.cameras", "shift-c"),
    (WHOLE_FILM, "shift-s"),
];

/// The keys of [`KEYS`] that the tables do not know yet and nobody else uses, added to the person's own.
pub fn missing_keys(now: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, Vec<String>> {
    let taken: Vec<keymap::Combo> = now.values().flatten().filter_map(|k| keymap::parse(k)).collect();
    KEYS.iter()
        .filter(|(id, key)| !now.contains_key(*id) && keymap::parse(key).is_some_and(|k| !taken.contains(&k)))
        .map(|(id, key)| (id.to_string(), vec![key.to_string()]))
        .collect()
}

/// Binds the keys of the frame that no table has yet. Runs at the start and when the keys change.
pub fn bind_keys(cx: &mut App) {
    let (name, mut own) = (prefs::get(cx).shortcuts.clone(), prefs::get(cx).keys.clone());
    let more = missing_keys(&keymap::merged(&name, &own));
    if more.keys().any(|id| keymap::keys_of(id, cx).is_empty()) {
        own.extend(more);
        keymap::apply(&name, &own, cx);
    }
}

fn editor(cx: &App) -> bool {
    app(cx).read(cx).page == Page::Editor
}

fn has_tool(id: &str, cx: &App) -> bool {
    editor(cx) && registry::tool(id, cx).is_some()
}

fn is_tool(id: &str, cx: &App) -> bool {
    app(cx).read(cx).frame.tool.as_deref() == Some(id)
}

fn turn_tool(id: &str, cx: &mut App) {
    app(cx).update(cx, |s, cx| s.turn_tool(id, cx));
}

fn is_list(id: &str, cx: &App) -> bool {
    let s = app(cx).read(cx);
    s.frame.left && s.frame.list == id
}

/// The key of a list. The lists that show the library also turn it to their part.
fn turn_list(id: &str, part: Option<&'static str>, window: &mut Window, cx: &mut App) {
    app(cx).update(cx, |s, cx| s.turn_list(id, cx));
    if let Some(part) = part.filter(|_| is_list(id, cx)) {
        crate::commands::run(part, window, cx);
    }
}

macro_rules! tool_command {
    ($tool:literal, $id:literal, $name:literal, $icon:literal) => {
        command($id, $name, "Tools", $icon, |_, cx| turn_tool($tool, cx)).when(|cx| has_tool($tool, cx)).checked(|cx| is_tool($tool, cx))
    };
}

macro_rules! list_command {
    ($list:literal, $id:literal, $name:literal, $icon:literal, $part:expr) => {
        command($id, $name, "View", $icon, |window, cx| turn_list($list, $part, window, cx)).when(editor).checked(|cx| is_list($list, cx))
    };
}

/// The commands of the frame. Those with an id of 0.1.0 keep the keys that id has in every set.
pub fn commands() -> Vec<CommandDef> {
    vec![
        list_command!("footage", "list.footage", "Footage, the list", "photo-video", None),
        list_command!("titles", "list.titles", "Titles, the list", "typography", None),
        list_command!("effects", "list.effects", "Effects, the list", "effects", None),
        list_command!("sound", "list.sound", "Sound, the list", "waveform", None),
        list_command!("captions", "list.captions", "Captions, the list", "subtitles", None),
        list_command!("looks", "list.looks", "Looks, the list", "color-swatch", None),
        list_command!("notes", "list.notes", "Notes, the list", "flag", None),
        command(LEFT, "Open or close the left side", "View", "layout-sidebar", |_, cx| app(cx).update(cx, |s, cx| s.turn_side(true, cx)))
            .when(editor)
            .checked(|cx| app(cx).read(cx).frame.left),
        command(RIGHT, "Open or close the right side", "View", "layout-sidebar-right", |_, cx| app(cx).update(cx, |s, cx| s.turn_side(false, cx)))
            .when(editor)
            .checked(|cx| app(cx).read(cx).frame.right),
        command(LARGE, "Large picture", "View", "arrows-maximize", |_, cx| app(cx).update(cx, |s, cx| s.turn_large(cx)))
            .when(editor)
            .checked(|cx| app(cx).read(cx).frame.large.is_some()),
        command(WHOLE_FILM, "The whole film", "View", "layout-grid", |_, cx| app(cx).update(cx, |s, cx| s.turn_whole_film(cx)))
            .when(|cx| editor(cx) && registry::whole_film(cx).is_some())
            .checked(|cx| app(cx).read(cx).frame.whole_film),
        command(BACK, "Back to the timeline", "Tools", "timeline", |_, cx| app(cx).update(cx, |s, cx| s.leave_tool(cx))).when(editor),
        tool_command!("settings", "open.settings", "All settings", "adjustments"),
        tool_command!("effects", "open.effects", "Effects", "effects"),
        tool_command!("colour", "workspace.colour", "Colour", "palette"),
        tool_command!("sound", "workspace.sound", "Sound", "volume"),
        tool_command!("movement", "workspace.motion", "Movement", "keyframe"),
        tool_command!("words", "open.words", "Words", "message"),
        tool_command!("masks", "open.masks", "Masks and tracking", "mask"),
        tool_command!("cameras", "open.cameras", "Cameras", "video"),
        tool_command!("library", "open.library", "Library", "package"),
        command("workspace.deliver", "Export, the view", "Tools", "export", |_, cx| turn_tool("export", cx)).when(can_export).checked(|cx| is_tool("export", cx)),
        command("file.export", "Export", "File", "export", |_, cx| app(cx).update(cx, |s, cx| s.show_tool("export", cx))).when(can_export),
    ]
}

/// Export is off while the film has no clip (3.5).
fn can_export(cx: &App) -> bool {
    has_tool("export", cx) && app(cx).read(cx).has_clips()
}

pub fn register(r: &mut Registry) {
    for c in commands() {
        r.command(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seven_lists_stand_in_the_order_of_the_design() {
        assert_eq!(LISTS.map(|l| l.name), ["Footage", "Titles", "Effects", "Sound", "Captions", "Looks", "Notes"]);
        assert_eq!(LISTS.map(|l| l.icon), ["photo-video", "typography", "effects", "waveform", "subtitles", "color-swatch", "flag"]);
        assert_eq!(list("looks").map(|l| l.command), Some("list.looks"));
    }

    #[test]
    fn every_list_and_tool_has_its_command() {
        let all = commands();
        let name = |id: &str| all.iter().find(|c| c.id == id).map(|c| c.name);
        for l in &LISTS {
            assert_eq!(name(l.command), Some(format!("{}, the list", l.name).as_str()), "{}", l.id);
        }
        for t in TOOLS.iter().filter(|t| t.id != "export") {
            assert_eq!(name(t.command), Some(t.name), "{}", t.id);
        }
        assert_eq!((name("workspace.deliver"), name("file.export")), (Some("Export, the view"), Some("Export")));
        assert_eq!((name(BACK), name(LARGE)), (Some("Back to the timeline"), Some("Large picture")));
        assert!(all.iter().filter(|c| c.id != "file.export" && c.id != BACK).all(|c| c.checked.is_some()), "a key that opens also closes, so each says whether it is open");
        let mut ids: Vec<_> = all.iter().map(|c| c.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len());
    }

    #[test]
    fn the_rows_of_the_right_side_keep_their_order() {
        let always: Vec<_> = TOOLS.iter().filter(|t| t.row == Row::Always).map(|t| t.name).collect();
        assert_eq!(always, ["Colour", "Sound", "Movement", "Masks and tracking", "Effects"]);
        assert_eq!(TOOLS[0].row, Row::First);
    }

    #[test]
    fn the_new_keys_are_those_of_the_design() {
        let all = commands();
        for (id, key) in KEYS {
            assert!(all.iter().any(|c| c.id == id), "{id}");
            assert!(keymap::parse(key).is_some(), "{key}");
        }
        assert_eq!(keymap::shown("mod-1"), if cfg!(target_os = "macos") { "\u{2318}1" } else { "Ctrl+1" });
    }

    #[test]
    fn a_key_somebody_has_is_left_alone() {
        let mut now = BTreeMap::new();
        assert_eq!(missing_keys(&now).len(), KEYS.len());
        now.insert("other.command".to_string(), vec!["f4".to_string()]);
        now.insert("list.notes".to_string(), vec![]);
        let more = missing_keys(&now);
        assert!(!more.contains_key("open.settings"), "F4 is taken");
        assert!(!more.contains_key("list.notes"), "the person took its key away");
        assert_eq!(more.len(), KEYS.len() - 2);
    }

    #[test]
    fn the_sets_of_keys_leave_the_new_keys_free() {
        for (name, _) in keymap::PRESETS {
            let more = missing_keys(&keymap::merged(name, &BTreeMap::new()));
            let free: Vec<_> = KEYS.iter().filter(|k| !more.contains_key(k.0)).map(|k| k.0).collect();
            let known = keymap::merged(name, &BTreeMap::new());
            assert!(free.iter().all(|id| known.contains_key(*id)), "{name}: a key of {free:?} is on another command");
        }
    }
}
