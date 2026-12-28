//! The names and the keys of the whole program, held against sections 9 and 10 of `docs/design.md` and against
//! `docs/shortcuts.md`, the page that `scripts/shortcut-docs.py` writes.
#![cfg(feature = "default")]

#[path = "../../vv-desk-base/src/not_used.rs"]
mod not_used;

use std::collections::{BTreeMap, HashMap, HashSet};

use vv_desk_frame::top::menu_of;
use vv_desktop::commands::{self, CommandDef};
use vv_desktop::keymap::{self, Combo};
use vv_desktop::registry::Registry;

const DESIGN: &str = include_str!("../../../docs/design.md");
const PAGE: &str = include_str!("../../../docs/shortcuts.md");

/// Every command of the program, as its menu and its field list them.
fn all() -> Vec<CommandDef> {
    let mut r = Registry::default();
    vv_desktop::register(&mut r);
    commands::listed(r.commands())
}

/// One row of a table of keys: heading, command, its keys, and the keys of the three other sets.
type Row = (String, String, String, [String; 3]);

/// The rows of the tables of keys in a text. A row for nine commands, "Cut to camera 1 to 9" with "1 to 9" or
/// "Alt 1 to Alt 9", is read as its nine rows.
fn rows(text: &str) -> Vec<Row> {
    let (mut out, mut heading) = (vec![], String::new());
    let one = |cell: &str, n: usize| match cell.split_once(" to ") {
        Some((first, _)) => format!("{}{n}", first.trim_end_matches('1')),
        None => cell.to_string(),
    };
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("**").and_then(|l| l.strip_suffix("**")) {
            heading = name.to_string();
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if !line.starts_with("| ") || cells.len() != 5 || cells[0] == "Command" {
            continue;
        }
        match cells[0].strip_suffix(" 1 to 9") {
            Some(name) => out.extend((1..=9).map(|n| (heading.clone(), format!("{name} {n}"), one(cells[1], n), [one(cells[2], n), one(cells[3], n), one(cells[4], n)]))),
            None => out.push((heading.clone(), cells[0].to_string(), cells[1].to_string(), [cells[2].to_string(), cells[3].to_string(), cells[4].to_string()])),
        }
    }
    out
}

/// The list of keys of the program, in the same form.
fn lines() -> Vec<Row> {
    keymap::lines(&all()).into_iter().map(|l| (l.heading.to_string(), l.name.to_string(), l.keys, l.others)).collect()
}

fn section(from: &str, to: &str) -> &'static str {
    let start = DESIGN.find(from).unwrap_or_else(|| panic!("docs/design.md has no {from}"));
    let end = DESIGN[start..].find(to).map_or(DESIGN.len(), |i| start + i);
    &DESIGN[start..end]
}

/// The form of today of `every_preset_uses_known_commands_and_keys_once`: the sets name commands as the program
/// lists them, so none that became one with another, and after merging no key belongs to two commands.
#[test]
fn every_key_set_uses_known_commands_and_keys_once() {
    let all = all();
    let ids: HashSet<&str> = all.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), all.len(), "a command is listed twice");
    for (name, _) in keymap::PRESETS {
        let own = keymap::preset(name);
        assert!(!own.is_empty(), "{name} is missing");
        for id in own.keys() {
            assert!(ids.contains(id.as_str()), "{name}: no command called {id}");
        }
        let mut seen: HashMap<Vec<Combo>, String> = HashMap::new();
        for (id, list) in keymap::merged(name, &BTreeMap::new()) {
            for k in list {
                let steps: Vec<Option<Combo>> = k.split(' ').map(keymap::parse).collect();
                assert!(steps.iter().all(Option::is_some), "{name}: '{k}' of {id} is not a key");
                if let Some(other) = seen.insert(steps.into_iter().flatten().collect(), id.clone()) {
                    panic!("{name}: '{k}' is on both {other} and {id}");
                }
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_list_of_section_10_4_is_the_list_of_the_program() {
    let design = rows(section("### 10.4 The complete list", "\n## 11."));
    let program = lines();
    assert_eq!(design.len(), 202, "section 10.4 lists the commands with a key in the V-O-U-Y set");
    let keyed = |rows: &[Row]| -> BTreeMap<String, (String, [String; 3])> { rows.iter().map(|r| (r.1.clone(), (r.2.clone(), r.3.clone()))).collect() };
    let (design, program) = (keyed(&design), keyed(&program));
    assert_eq!((design.len(), program.len()), (202, 202), "a name stands twice");
    for (name, keys) in &design {
        assert_eq!(program.get(name), Some(keys), "{name}: section 10.4 and the key sets differ");
    }
    for name in program.keys() {
        assert!(design.contains_key(name), "{name} has a key and is not in section 10.4");
    }
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_page_of_keys_is_what_the_program_has() {
    let (mut page, mut program) = (rows(PAGE), lines());
    assert!(PAGE.contains("Commands with a key: V-O-U-Y 202, Final Cut Pro 199, Premiere Pro 197, DaVinci Resolve 199."));
    page.sort();
    program.sort();
    for row in &program {
        assert!(page.contains(row), "docs/shortcuts.md lacks {row:?}. Run scripts/shortcut-docs.py.");
    }
    for row in &page {
        assert!(program.contains(row), "docs/shortcuts.md has {row:?} and the program has not. Run scripts/shortcut-docs.py.");
    }
    assert_eq!(page.len(), program.len());
}

#[test]
fn no_name_of_the_program_holds_a_word_the_design_does_not_use() {
    let not_used = not_used::rows(DESIGN);
    let all = all();
    for c in &all {
        assert_eq!(not_used::word(c.name, &not_used), None, "{}: \"{}\". Give it its name in WORDS of commands.rs", c.id, c.name);
        assert_eq!(not_used::word(c.group, &not_used), None, "{}: the heading \"{}\". Give it its heading in HEADINGS of commands.rs", c.id, c.group);
        assert!(!c.name.contains(['\u{2014}', '\u{2013}']) && !c.name.is_empty() && !c.name.ends_with('.'), "{}: \"{}\"", c.id, c.name);
    }
    let mut names = HashSet::new();
    for c in &all {
        assert!(names.insert(c.name), "two commands are called \"{}\", so the field cannot tell them apart", c.name);
    }
}

#[test]
fn a_camera_clip_is_made_and_put_in_step_by_name() {
    let all = all();
    for (id, name) in [("cameras.make", "Make a camera clip"), ("cameras.step", "Put the cameras in step again"), ("cameras.flat", "Open as a flat clip"), ("export.as_written", "As it will be written")] {
        let c = all.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id} is not in the menu"));
        assert_eq!(c.name, name);
    }
}

#[test]
fn every_heading_stands_in_its_group_of_the_menu() {
    // File, Edit, Clip, Mark, View, Tools, AI, Help, as the menu button shows them (3.5).
    let groups: [&[&str]; 8] = [
        &["File", "Export"],
        &["Edit"],
        &["Clip"],
        &["Mark"],
        &["View", "Playback", "Timeline"],
        &["Tools", "Effects and settings", "Colour", "Sound", "Movement", "Words and captions", "Cameras", "Library"],
        &["AI"],
        &["Help"],
    ];
    for c in all() {
        let group = groups.iter().position(|g| g.contains(&c.group)).unwrap_or_else(|| panic!("{}: the heading \"{}\" is not one of the design", c.id, c.group));
        assert_eq!(menu_of(c.group), group, "{}: \"{}\" stands in another group of the menu", c.id, c.group);
    }
}

#[test]
fn the_commands_of_the_frame_stand_in_the_list_of_the_program() {
    let all = all();
    let built_in: HashSet<&str> = commands::built_in().iter().map(|c| c.id).collect();
    let of = |id: &str| all.iter().find(|c| c.id == id).map(|c| (c.name, c.group));
    // The frame calls them by these ids, and they have the names and the groups of the design.
    for list in &vv_desk_frame::frame::LISTS {
        let (name, heading) = of(list.command).unwrap_or_else(|| panic!("no command {}", list.command));
        assert_eq!((name.to_string(), heading), (format!("{}, the list", list.name), "View"), "{}", list.id);
        assert!(built_in.contains(list.command), "{}", list.command);
    }
    for tool in vv_desk_frame::frame::TOOLS.iter().filter(|t| t.id != "export") {
        assert_eq!(of(tool.command), Some((tool.name, "Tools")), "{}", tool.id);
        assert!(built_in.contains(tool.command), "{}", tool.command);
    }
    use vv_desk_frame::frame::{BACK, LARGE, LEFT, RIGHT, WHOLE_FILM};
    assert_eq!(of(BACK), Some(("Back to the timeline", "Tools")));
    assert_eq!(of(LARGE), Some(("Large picture", "View")));
    assert_eq!((of(LEFT), of(RIGHT)), (Some(("Open or close the left side", "View")), Some(("Open or close the right side", "View"))));
    assert_eq!(of(WHOLE_FILM), Some(("The whole film", "View")));
    assert_eq!((of("file.export"), of("open.assistant")), (Some(("Export", "File")), Some(("Open the talk", "AI"))));
    // Every command the frame registers is one of the list, and every key it asks for is in the V-O-U-Y set already.
    for c in vv_desk_frame::frame::commands() {
        assert!(of(c.id).is_some(), "{}", c.id);
    }
    assert!(vv_desk_frame::frame::missing_keys(&keymap::preset("vouy")).is_empty());
}
