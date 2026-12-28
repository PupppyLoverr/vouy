//! Reads the "Not used" columns of section 9 of `docs/design.md`, for tests that hold the names of the program
//! against them. This file is part of no program: the tests of `commands.rs` and those of the whole program
//! (`crates/vv-desktop/tests/keys.rs`) take it in by its path.

/// Words of a "Not used" column that the design uses itself for another thing, each with a place where it does.
pub const OTHER_SENSE: &[(&str, &str)] = &[
    ("sequence", "\"New sequence\" keeps its key"),
    ("history", "\"Undo history\" (Ctrl Alt Z)"),
    ("monitor", "| Mute the monitor |"),
    ("folder", "| Add a folder (Ctrl Shift I) |"),
    ("close", "| Close the film |"),
    ("stop", "| Play or stop |"),
    ("start", "| Go to the start |"),
    ("turn", "| Turn the row into a graph |"),
    ("scope", "one scope with a `select` for its kind"),
];

/// The words of a text, in small letters. A hyphen stays inside its word.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !(c.is_alphanumeric() || c == '-')).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The rows of the tables of section 9: the cell with the word that is used, and what is not used for it.
/// An entry that holds only for one thing, such as "clips (for files)", cannot be found by reading a name and
/// is left out, except "(as a command)".
pub fn rows(design: &str) -> Vec<(String, Vec<String>)> {
    let section = design.lines().skip_while(|l| !l.starts_with("## 9. Words")).skip(1).take_while(|l| !l.starts_with("### 9.4"));
    let mut rows = vec![];
    for line in section.filter(|l| l.starts_with("| ") && !l.starts_with("| Word")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let (Some(used), Some(last)) = (cells.first(), cells.last()) else { continue };
        let mut entries = vec![];
        let (mut depth, mut entry) = (0, String::new());
        for c in last.chars().chain([',']) {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if c == ',' && depth == 0 {
                entries.push(std::mem::take(&mut entry));
            } else {
                entry.push(c);
            }
        }
        let entries = entries.iter().map(|e| e.trim()).filter(|e| !e.contains('(') || e.contains("(as a command)"));
        let entries: Vec<String> = entries.map(|e| e.split('(').next().unwrap_or_default().trim().to_string()).filter(|e| !e.is_empty()).collect();
        rows.push((used.to_string(), entries));
    }
    rows
}

/// The entry of a "Not used" column that a name holds, if any. One word also counts in its plural. A name that is
/// the word of a row is not held against that row: "New empty film" is right though "Empty film" is not used.
pub fn word(name: &str, rows: &[(String, Vec<String>)]) -> Option<String> {
    let have = words(name);
    for (used, entries) in rows {
        if used.to_lowercase().contains(&name.to_lowercase()) {
            continue;
        }
        for entry in entries {
            let want = words(entry);
            let found = match want.as_slice() {
                [one] => !OTHER_SENSE.iter().any(|o| o.0 == one) && have.iter().any(|w| w == one || *w == format!("{one}s")),
                many => !many.is_empty() && have.windows(many.len()).any(|w| w == many),
            };
            if found {
                return Some(entry.clone());
            }
        }
    }
    None
}
