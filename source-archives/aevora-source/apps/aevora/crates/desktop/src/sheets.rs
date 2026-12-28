use crate::commands;
use crate::kit::{Answer, Dialog, Field, Txt, confirm, keycaps, keys};
use crate::shell::Shell;
use crate::toast::plain;
use crate::welcome::Welcome;
use eframe::egui;
use egui::{Align, Layout, vec2};

/// Sheets that belong to the whole app.
#[derive(Default)]
pub struct Sheets {
    pub shortcuts: bool,
    /// Why closing would lose something.
    pub unsaved: Option<String>,
    pub leave_anyway: bool,
    welcome: Welcome,
}

type Keys = (&'static str, &'static [(&'static str, &'static str)]);

/// Keys that belong to one view and are not commands.
const TASKS: Keys = (
    "Lists of tasks",
    &[
        ("N", "New task"),
        ("Space", "Done or not done"),
        ("Enter", "Open"),
        ("1  2  3  0", "High, medium, low, no priority"),
        ("T  E", "Plan for today, for this evening"),
        ("D  L  P  S", "Plan, length, project, state"),
        ("F2", "Rename"),
        ("Shift Up  Down", "Pick several"),
        ("Ctrl A  Esc", "Pick all, pick nothing"),
        ("Delete", "Delete"),
    ],
);
const SHELVES: Keys = (
    "Lists of notes and documents",
    &[
        ("Arrows  Enter", "Move, open"),
        ("N  F2", "New page, rename"),
        ("Ctrl F", "Filter"),
        ("Ctrl A  Esc", "Pick all, pick nothing"),
        ("Delete", "Delete"),
    ],
);
const LOCAL: [Keys; 3] = [
    (
        "Pages",
        &[
            ("/", "All kinds of blocks"),
            ("[[", "Link to a page"),
            ("Ctrl B", "Bold"),
            ("Ctrl I", "Italic"),
            ("Ctrl Shift X", "Strike"),
            ("Ctrl `", "Code"),
            ("Ctrl Shift K", "Link"),
            ("Ctrl Alt 1  2  3", "Heading"),
            ("Ctrl Enter", "Checkbox"),
            ("Shift Enter", "New line in the same item"),
            ("Tab  Shift Tab", "Indent, outdent"),
            ("Ctrl F", "Find in the page"),
        ],
    ),
    (
        "Calendar",
        &[
            ("T", "Today"),
            ("D  W  M  A", "Day, week, month, agenda"),
            ("Left  Right", "Period before, period after"),
            ("Shift arrows", "Move through days and hours"),
            ("E  Enter", "New event"),
            ("N", "New task"),
            ("+  -", "Higher or lower hours"),
            ("1 to 9", "Color of the chosen event"),
            ("Alt Up  Down", "Chosen event earlier or later"),
            ("Ctrl D  Delete", "Duplicate, delete the chosen event"),
        ],
    ),
    (
        "Canvas",
        &[
            ("V  H", "Select, move the view"),
            ("C  S  T", "Card, sticky note, text"),
            ("R  O  F", "Rectangle, ellipse, frame"),
            ("A  M", "Connector, mind map"),
            ("P  E", "Pen, eraser"),
            ("Enter", "Place the object of the tool, or open it"),
            ("F2", "Edit"),
            ("Tab  Enter", "On a topic: one below, one beside"),
            (".", "Fold a branch"),
            ("Space drag", "Move the view"),
            ("Ctrl 0  +  -", "Actual size, larger, smaller"),
            ("Shift 1  2", "Show everything, show the selection"),
            ("Arrows", "Move by 1, with Shift by 10"),
            ("Alt arrows", "Select the nearest object"),
            ("Shift A", "Connect the selection"),
            ("Ctrl A  Esc", "Select everything, nothing"),
            ("Ctrl D  Delete", "Duplicate, delete"),
            ("Alt drag", "Drag a copy"),
            ("Ctrl G  Ctrl Shift G", "Group, ungroup"),
            ("Ctrl Shift L", "Lock or unlock"),
            ("Ctrl ]  Ctrl [", "To the front, to the back"),
            ("Ctrl F", "Find on the canvas"),
            ("Shift F10", "Menu of the selection"),
            ("F6", "Go to the tools and bars"),
        ],
    ),
];

impl Sheets {
    pub fn show(&mut self, shell: &mut Shell) {
        self.welcome.show(shell);
        if self.shortcuts {
            self.shortcuts = shortcuts(shell);
        }
        if let Some(problem) = &self.unsaved {
            let text = format!("{}. If you leave now, the last changes are lost.", plain(problem));
            match confirm(&shell.ctx, "unsaved", "Some changes are not saved", &text, "Leave anyway", true) {
                Answer::Waiting => {}
                Answer::Yes => (self.unsaved, self.leave_anyway) = (None, true),
                Answer::No => self.unsaved = None,
            }
        }
    }
}

fn shortcuts(shell: &Shell) -> bool {
    Dialog::new("shortcuts", "Keyboard shortcuts").width(720.0).show(&shell.ctx, shortcut_list)
}

/// Every key, with a field that finds one.
pub fn shortcut_list(ui: &mut egui::Ui) {
    let id = egui::Id::unique("find a shortcut");
    let mut find = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
    Field::new("find a shortcut", "Find a shortcut").icon("search").show(ui, &mut find);
    ui.add_space(14.0);
    let words = find.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(id, find));
    let list = commands::all();
    let mut everywhere = Vec::new();
    for command in &list {
        everywhere.extend(command.keys.as_ref().map(|shortcut| (keys(shortcut), command.label)));
    }
    let local = |(name, pairs): &Keys| (*name, pairs.iter().map(|(keys, label)| (keys.to_string(), *label)).collect());
    let mut groups: Vec<(&str, Vec<(String, &str)>)> = vec![("Everywhere", everywhere)];
    groups.extend([TASKS, SHELVES].iter().chain(&LOCAL).map(local));
    for (name, pairs) in &mut groups {
        let whole = name.to_lowercase().contains(&words);
        pairs.retain(|(keys, label)| whole || label.to_lowercase().contains(&words) || keys.to_lowercase() == words);
    }
    groups.retain(|(_, pairs)| !pairs.is_empty());
    if groups.is_empty() {
        Txt::new("No shortcut has these words.").muted().show(ui);
        return;
    }
    let first = groups.iter().position(|(name, _)| *name == "Pages").unwrap_or(groups.len());
    let two = ui.available_width() > 460.0 && first > 0 && first < groups.len();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 32.0;
        ui.columns(if two { 2 } else { 1 }, |columns| {
            columns.iter_mut().for_each(|ui| ui.spacing_mut().item_spacing = vec2(6.0, 0.0));
            for (at, (name, pairs)) in groups.iter().enumerate() {
                let ui = &mut columns[usize::from(two && at >= first)];
                heading(ui, name);
                for (keys, label) in pairs {
                    pair(ui, keys, label);
                }
                ui.add_space(18.0);
            }
        });
    });
}

fn heading(ui: &mut egui::Ui, text: &str) {
    Txt::section(text).show(ui);
    ui.add_space(4.0);
}

fn pair(ui: &mut egui::Ui, keys: &str, label: &str) {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(28.0);
        keycaps(ui, keys);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            Txt::new(label).size(13.0).line(20.0).soft().one_line().show(ui);
        });
    });
}
