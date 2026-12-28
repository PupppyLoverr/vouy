use crate::kit;
use crate::route::{Part, Route, Section};
use crate::shell::Cmd;
use core_model::pages::Shelf;
use eframe::egui;
use egui::{Event, Key, KeyboardShortcut, Modifiers};

/// One line of the palette and of the list of shortcuts.
pub struct Command {
    pub label: &'static str,
    pub icon: &'static str,
    pub keys: Option<KeyboardShortcut>,
    pub cmd: Cmd,
}

const fn ctrl(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND, key))
}

const fn ctrl_shift(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key))
}

const fn alt(key: Key) -> Option<KeyboardShortcut> {
    Some(KeyboardShortcut::new(Modifiers::ALT, key))
}

const DIGITS: [Key; 7] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7];

pub fn all() -> Vec<Command> {
    let mut list = Vec::new();
    let mut add = |label, icon, keys, cmd| list.push(Command { label, icon, keys, cmd });
    add("Quick capture", "bulb", ctrl_shift(Key::Space), Cmd::Capture);
    add("New note", "notes", ctrl(Key::N), Cmd::NewNote);
    add("New document", "documents", ctrl_shift(Key::N), Cmd::NewDocument);
    add("New task", "tasks", ctrl(Key::T), Cmd::NewTask);
    add("New event", "calendar", ctrl(Key::E), Cmd::NewEvent(None));
    add("New canvas", "canvas", ctrl_shift(Key::C), Cmd::NewCanvas);
    add("New project", "projects", ctrl_shift(Key::P), Cmd::NewProject);
    for (section, digit) in Section::MAIN.into_iter().zip(DIGITS) {
        let label = match section {
            Section::Home => "Go to Home",
            Section::Calendar => "Go to Calendar",
            Section::Tasks => "Go to Tasks",
            Section::Notes => "Go to Notes",
            Section::Documents => "Go to Documents",
            Section::Canvas => "Go to Canvases",
            _ => "Go to Projects",
        };
        add(label, section.icon(), ctrl(digit), Cmd::Go(section.route()));
    }
    add("Journal of today", "journal", ctrl(Key::J), Cmd::Go(Route::Journal(None)));
    add("Agents", "agent", None, Cmd::Go(Section::Agents.route()));
    add("Search everything", "search", ctrl_shift(Key::F), Cmd::Go(Route::Search));
    add("Open the trash", "trash", None, Cmd::Go(Route::Trash));
    add("Settings", "settings", ctrl(Key::Comma), Cmd::Go(Route::Settings(Part::General)));
    add("Back", "arrow-left", alt(Key::ArrowLeft), Cmd::Back);
    add("Forward", "arrow-right", alt(Key::ArrowRight), Cmd::Forward);
    add("New tab", "plus", None, Cmd::OpenTab(Route::Home(None)));
    add("Close tab", "close", ctrl(Key::W), Cmd::CloseTab);
    add("Next tab", "arrow-right", Some(KeyboardShortcut::new(Modifiers::CTRL, Key::Tab)), Cmd::NextTab);
    add(
        "Previous tab",
        "arrow-left",
        Some(KeyboardShortcut::new(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab)),
        Cmd::PrevTab,
    );
    add("Open the closed tab again", "undo", ctrl_shift(Key::T), Cmd::ReopenTab);
    add("Start or stop the timer", "timer", ctrl_shift(Key::Enter), Cmd::ToggleTimer);
    add("Show or hide the sidebar", "sidebar", ctrl(Key::Backslash), Cmd::ToggleSidebar);
    add("Show or hide the inspector", "inspector", ctrl_shift(Key::I), Cmd::ToggleInspector);
    add("Undo", "undo", ctrl(Key::Z), Cmd::Undo);
    add("Redo", "redo", ctrl_shift(Key::Z), Cmd::Redo);
    add("Save now", "check", ctrl(Key::S), Cmd::Save);
    add("Import notes", "import", None, Cmd::ImportNotes(Shelf::Notes));
    add("Import documents", "import", None, Cmd::ImportNotes(Shelf::Documents));
    add("Import a calendar file", "import", None, Cmd::ImportCalendar);
    add("Import a canvas", "import", None, Cmd::ImportCanvas);
    add("Keyboard shortcuts", "keyboard", ctrl(Key::Slash), Cmd::Shortcuts);
    add("Command palette", "search", ctrl(Key::K), Cmd::Palette);
    add("Quit", "close", ctrl(Key::Q), Cmd::Quit);
    list
}

/// The shortcut of a command, written out for a menu or tooltip.
pub fn keys_for(cmd: &Cmd) -> String {
    all().iter().find(|c| c.cmd == *cmd).and_then(|c| c.keys.as_ref()).map(kit::keys).unwrap_or_default()
}

/// The shortcuts that count now. While text is being edited, the keys that edit
/// text stay with the text. A field where nothing was typed yet has no use for
/// them.
fn shortcuts(ctx: &egui::Context) -> Vec<(KeyboardShortcut, Cmd)> {
    let typing = ctx.text_edit_focused() && !kit::is_untouched(ctx);
    let mut list: Vec<(KeyboardShortcut, Cmd)> = all().into_iter().filter_map(|c| Some((c.keys?, c.cmd))).collect();
    list.push((KeyboardShortcut::new(Modifiers::COMMAND, Key::Y), Cmd::Redo));
    list.retain(|(keys, cmd)| {
        let of_text = matches!(cmd, Cmd::Undo | Cmd::Redo) || keys.conflicts_with_text_editing();
        !(typing && of_text)
    });
    // Matching ignores an extra Shift, so the longer shortcut goes first.
    list.sort_by_key(|(keys, _)| !keys.modifiers.shift);
    list
}

/// Takes the shortcut a person pressed.
pub fn pressed(ctx: &egui::Context) -> Option<Cmd> {
    if ctx.input(|i| i.events.is_empty()) {
        return None;
    }
    let list = shortcuts(ctx);
    ctx.input_mut(|input| list.into_iter().find_map(|(keys, cmd)| input.consume_shortcut(&keys).then_some(cmd)))
}

/// What is typed right after a shortcut. It is meant for what the shortcut
/// opens, which has the keyboard two frames later.
#[derive(Default)]
pub struct Ahead {
    events: Vec<Event>,
    frames: u8,
}

impl Ahead {
    /// Holds back what comes too early. Goes before everything that reads keys.
    pub fn hold(&mut self, ctx: &egui::Context) {
        self.frames = self.frames.saturating_sub(1);
        let mut events = std::mem::take(&mut self.events);
        events.extend(ctx.input_mut(|i| std::mem::take(&mut i.events)));
        let list = if self.frames == 0 && events.iter().any(is_combination) { shortcuts(ctx) } else { Vec::new() };
        let is_shortcut = |event: &Event| match event {
            Event::Key { key, modifiers, pressed: true, .. } => {
                list.iter().any(|(s, _)| *key == s.logical_key && modifiers.matches_logically(s.modifiers))
            }
            _ => false,
        };
        let mut cut = if self.frames > 0 { 0 } else { events.len() };
        if let Some(at) = events.iter().position(is_shortcut) {
            (cut, self.frames) = (at + 1, 2);
        }
        let (typed, rest): (Vec<Event>, Vec<Event>) = events.split_off(cut).into_iter().partition(is_typed);
        self.events = typed;
        events.extend(rest);
        ctx.input_mut(|i| i.events = events);
        if self.frames > 0 {
            ctx.request_repaint();
        }
    }
}

fn is_combination(event: &Event) -> bool {
    matches!(event, Event::Key { pressed: true, modifiers, .. } if modifiers.command || modifiers.alt)
}

fn is_typed(event: &Event) -> bool {
    matches!(event, Event::Text(_) | Event::Paste(_) | Event::Ime(_) | Event::Key { pressed: true, .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_commands_share_a_shortcut() {
        let list = all();
        for (i, a) in list.iter().enumerate() {
            for b in &list[i + 1..] {
                assert!(a.keys.is_none() || a.keys != b.keys, "{} and {}", a.label, b.label);
                assert_ne!(a.label, b.label);
            }
        }
    }
}
