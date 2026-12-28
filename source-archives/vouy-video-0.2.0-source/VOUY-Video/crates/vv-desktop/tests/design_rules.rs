//! Rules of `docs/design.md` that can be counted in the source of the window, all crates named `vv-desk…`. Each file
//! has a ceiling for each count, and a ceiling only goes down: the test fails for a file that went up and names it.
//!
//! What is counted, in lines that are not comments:
//! - uses of the names of version 0.1.0 that section 2.10 lists as aliases. The names are read from that section. A
//!   colour counts where it is read from the theme: `t.muted`, `th.accent`, `Theme::get(cx).panel`. So a track that
//!   is called `t` counts with `t.muted` too; call it something else. `theme.rs`, which holds the aliases, is left out.
//! - `.small()`, the buttons of 22. No button is lower than 24.
//! - `cursor_pointer()` outside a function with `link` in its name. The pointer is the hand only on links.
//! - text sizes under 12 written as `text_size(px(10.))` or `font_size: px(11.)`. A size that is passed as a number
//!   to a drawing function is not seen.
//! - rows and folds of their own outside `crates/vv-desk-base/src/ui`: a function called `row`, `fold` or `section`,
//!   or ending in `_row`, `_fold` or `_section`, that returns an element.
//! - controls and menu rows that are off without a reason, outside `crates/vv-desk-base/src/ui`: `.disabled(yes or no)`.
//!   Use `.off(reason)`, which takes the words of the tip, or `.command(id)` and [`commands::why`]. They have a table of
//!   their own, `NO_REASON`, printed with the other one.
//!
//! After work that brought counts down, print the table again and paste it over `CEILINGS`:
//! `DESIGN_RULES=table cargo test -p vv-desktop --test design_rules -- --nocapture`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const RULES: [&str; 5] = ["names of 0.1.0 (design.md 2.10)", ".small()", "cursor_pointer() outside links", "text sizes under 12", "rows and folds of their own"];

/// Today's counts, in the order of `RULES`, for each file that has any. A file that is not here has ceilings of 0.
const CEILINGS: &[(&str, [usize; 5])] = &[
    ("vv-desk-ai/src/connections/own/page.rs", [0, 0, 0, 0, 4]),
    ("vv-desk-ai/src/connections/servers.rs", [0, 0, 0, 0, 1]),
    ("vv-desk-ai/src/connections/services.rs", [0, 0, 0, 0, 1]),
    ("vv-desk-base/src/registry.rs", [1, 0, 0, 0, 0]),
    ("vv-desk-details/src/inspector/rows.rs", [0, 1, 0, 0, 0]),
    // A finding with its buttons, a round choice, and a film of the queue with its picture: no part of `ui` has these.
    ("vv-desk-export/src/export/checks.rs", [0, 0, 0, 0, 1]),
    ("vv-desk-export/src/export/formats.rs", [0, 0, 0, 0, 1]),
    ("vv-desk-export/src/queue/mod.rs", [0, 0, 0, 0, 3]),
    ("vv-desk-lists/src/effects/mod.rs", [0, 1, 0, 0, 0]),
    ("vv-desk-lists/src/footage/facts.rs", [0, 1, 0, 0, 0]),
    ("vv-desk-lists/src/footage/mod.rs", [0, 2, 0, 0, 1]),
    ("vv-desk-lists/src/library/mod.rs", [0, 1, 0, 0, 0]),
];

/// How often a file turns something off without saying why. A file that is not here has a ceiling of 0.
const NO_REASON: &[(&str, usize)] = &[];

fn crates() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The names of version 0.1.0 from the table of section 2.10: fields of the theme that have another name now, and
/// other names such as `TEXT_XS` and `ClipColor`.
fn old_names() -> (Vec<String>, Vec<String>) {
    let path = crates().join("../docs/design.md");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let section: Vec<&str> = text.lines().skip_while(|l| !l.starts_with("### 2.10")).skip(1).take_while(|l| !l.starts_with('#')).collect();
    assert!(!section.is_empty(), "docs/design.md has no section 2.10");
    let ticked = |text: &str| text.split('`').skip(1).step_by(2).map(String::from).collect::<Vec<_>>();
    // What the paragraphs before the table name is new.
    let new: Vec<String> = section.iter().take_while(|l| !l.starts_with('|')).flat_map(|l| ticked(l)).collect();
    let (mut fields, mut others) = (vec![], vec![]);
    for row in section.iter().filter(|l| l.starts_with('|')).skip(2) {
        for name in ticked(row.split('|').nth(1).unwrap_or_default()) {
            let name = name.trim_end_matches("()").to_string();
            if name.starts_with('.') {
                // `.small()` has a count of its own.
            } else if name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                if !new.contains(&name) {
                    fields.push(name);
                }
            } else {
                others.push(name);
            }
        }
    }
    for known in ["window", "muted", "accent", "on_danger", "shadow"] {
        assert!(fields.iter().any(|f| f == known), "section 2.10 no longer lists `{known}`: {fields:?}");
    }
    for same in ["hover", "line", "text", "faint", "scrim"] {
        assert!(!fields.iter().any(|f| f == same), "`{same}` is a name of today too");
    }
    for known in ["TEXT_XS", "ROW", "RADIUS_LG", "ClipColor", "Theme::clip", "LABELS"] {
        assert!(others.iter().any(|f| f == known), "section 2.10 no longer lists `{known}`: {others:?}");
    }
    (fields, others)
}

fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// How often `name` stands in the line as a whole word.
fn whole(line: &str, name: &str) -> impl Iterator<Item = usize> {
    line.match_indices(name).map(|m| m.0).filter(move |at| !line[..*at].ends_with(word) && !line[at + name.len()..].starts_with(word)).collect::<Vec<_>>().into_iter()
}

/// True when the text ends with something that is the theme.
fn theme(before: &str) -> bool {
    ["Theme::get(cx)", "Theme::dark()", "Theme::light()"].iter().any(|t| before.ends_with(t))
        || ["t", "th", "theme"].iter().any(|t| before.strip_suffix(t).is_some_and(|rest| !rest.ends_with(word) && !rest.ends_with('.')))
}

/// A number below 12 at the start of the text, as in `10.)` or `11.5)`.
fn under_12(text: &str) -> bool {
    let number: String = text.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    !number.is_empty() && number.trim_end_matches('.').parse::<f32>().is_ok_and(|n| n < 12.)
}

fn count(file: &str, text: &str, names: &(Vec<String>, Vec<String>)) -> [usize; 5] {
    let mut n = [0; 5];
    let (holds_aliases, shared) = (file == "vv-desk-base/src/theme.rs", file.starts_with("vv-desk-base/src/ui/"));
    let mut function = String::new();
    let lines: Vec<&str> = text.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        if let Some(at) = whole(line, "fn").next() {
            let name: String = line[at + 2..].trim_start().chars().take_while(|c| word(*c)).collect();
            if !name.is_empty() {
                // The head of the function, as far as its body.
                let head: String = lines[i..lines.len().min(i + 12)].join(" ");
                let head = head.split(['{', ';']).next().unwrap_or_default();
                let own = ["row", "fold", "section"].iter().any(|k| name == *k || name.ends_with(&format!("_{k}")));
                if own && !shared && ["Element", "Div"].iter().any(|k| head.split("->").nth(1).is_some_and(|out| out.contains(k))) {
                    n[4] += 1;
                }
                function = name;
            }
        }
        if !holds_aliases {
            for field in &names.0 {
                n[0] += whole(line, field).filter(|at| line[..*at].strip_suffix('.').is_some_and(theme) && !line[at + field.len()..].starts_with('(')).count();
            }
            for other in &names.1 {
                n[0] += match other.as_str() {
                    "Theme::clip" => whole(line, "Theme::clip").count() + whole(line, "clip").filter(|at| line[..*at].strip_suffix('.').is_some_and(theme) && line[at + 4..].starts_with('(')).count(),
                    other => whole(line, other).count(),
                };
            }
        }
        n[1] += line.matches(".small()").count();
        if !function.contains("link") {
            n[2] += line.matches("cursor_pointer()").count();
        }
        for size in ["text_size(px(", "font_size(px(", "font_size: px("] {
            n[3] += line.match_indices(size).filter(|(at, _)| under_12(&line[at + size.len()..])).count();
        }
    }
    n
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for path in read.flatten().map(|f| f.path()) {
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn without_reason(file: &str, text: &str) -> usize {
    if file.starts_with("vv-desk-base/src/ui/") {
        return 0;
    }
    text.lines().filter(|l| !l.trim_start().starts_with("//")).map(|l| l.matches(".disabled(").count()).sum()
}

/// Every source file of the window with its path from `crates`.
fn window_files() -> Vec<(String, String)> {
    let root = crates();
    let mut files = vec![];
    for dir in std::fs::read_dir(&root).unwrap().flatten().map(|d| d.path()) {
        if dir.file_name().is_some_and(|n| n.to_string_lossy().starts_with("vv-desk")) {
            sources(&dir.join("src"), &mut files);
        }
    }
    assert!(files.len() > 100, "the sources of the window were not found under {}", root.display());
    let named = |path: PathBuf| (path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read_to_string(&path).unwrap_or_default());
    files.into_iter().map(named).collect()
}

/// The counts of every source file of the window that has any, by its path from `crates`.
fn counts() -> BTreeMap<String, [usize; 5]> {
    let names = old_names();
    let all = window_files().into_iter().map(|(file, text)| (count(&file, &text, &names), file));
    all.filter(|(n, _)| *n != [0; 5]).map(|(n, file)| (file, n)).collect()
}

#[test]
fn what_is_off_says_why() {
    let now: BTreeMap<String, usize> = window_files().into_iter().map(|(file, text)| (without_reason(&file, &text), file)).filter(|(n, _)| *n > 0).map(|(n, file)| (file, n)).collect();
    if std::env::var("DESIGN_RULES").is_ok_and(|v| v == "table") {
        println!("NO_REASON");
        for (file, n) in &now {
            println!("    (\"{file}\", {n}),");
        }
    }
    let ceilings: BTreeMap<&str, usize> = NO_REASON.iter().copied().collect();
    assert_eq!(ceilings.len(), NO_REASON.len(), "a file is in NO_REASON twice");
    println!("off without a reason: {} of {} allowed", now.values().sum::<usize>(), ceilings.values().sum::<usize>());
    let up: Vec<String> = now
        .iter()
        .map(|(file, n)| (file, *n, ceilings.get(file.as_str()).copied().unwrap_or(0)))
        .filter(|(_, n, ceiling)| n > ceiling)
        .map(|(file, n, ceiling)| format!("  crates/{file}: {n}, its ceiling is {ceiling}"))
        .collect();
    assert!(up.is_empty(), "A control or a menu row that is off says why (docs/design.md, 2.9 and 4.1). Use .off(reason) in the place of .disabled(..):\n{}", up.join("\n"));
    assert_eq!(without_reason("vv-desk-x/src/a.rs", "a.disabled(!ok);\n// b.disabled(true)\nc.off(why).disabled(x)"), 2);
    assert_eq!(without_reason("vv-desk-base/src/ui/menu.rs", "a.disabled(true)"), 0);
}

#[test]
fn the_counts_only_go_down() {
    let now = counts();
    if std::env::var("DESIGN_RULES").is_ok_and(|v| v == "table") {
        for (file, n) in &now {
            println!("    (\"{file}\", {n:?}),");
        }
    }
    let ceilings: BTreeMap<&str, [usize; 5]> = CEILINGS.iter().copied().collect();
    assert_eq!(ceilings.len(), CEILINGS.len(), "a file is in CEILINGS twice");
    let (mut up, mut sum, mut allowed) = (vec![], [0; 5], [0; 5]);
    for (file, n) in &now {
        let ceiling = ceilings.get(file.as_str()).copied().unwrap_or_default();
        for rule in 0..RULES.len() {
            sum[rule] += n[rule];
            if n[rule] > ceiling[rule] {
                up.push(format!("  crates/{file}: {} went up to {}, its ceiling is {}", RULES[rule], n[rule], ceiling[rule]));
            }
        }
    }
    CEILINGS.iter().for_each(|c| (0..RULES.len()).for_each(|rule| allowed[rule] += c.1[rule]));
    for rule in 0..RULES.len() {
        println!("{}: {} of {} allowed", RULES[rule], sum[rule], allowed[rule]);
    }
    assert!(
        up.is_empty(),
        "The design rules allow less of this, not more. New code uses the names and the controls of docs/design.md.\n{}\nA file that is not in CEILINGS of crates/vv-desktop/tests/design_rules.rs has ceilings of 0.",
        up.join("\n")
    );
}

#[test]
fn the_counting_sees_what_it_should() {
    let names = (vec!["muted".to_string(), "panel".into(), "selected".into()], vec!["TEXT_XS".to_string(), "ROW".into(), "Theme::clip".into()]);
    let n = |text: &str| count("vv-desk-x/src/a.rs", text, &names);
    assert_eq!(n("let c = if on { t.text } else { t.muted };")[0], 1);
    assert_eq!(n("div().bg(Theme::get(cx).panel).text_size(TEXT_XS).h(ROW)")[0], 3);
    assert_eq!(n("let x = th.selected; let y = t.clip(3); let z = Theme::clip(1);")[0], 3);
    // Not the theme: a field of something else, a method, a longer name, a comment.
    assert_eq!(n("if track.muted || self.selected.is_some() || st.muted { t.selected(); }")[0], 0);
    assert_eq!(n("let a = TEXT_XSS + ARROW + t.muted_text;")[0], 0);
    assert_eq!(n("    // t.muted is gone")[0], 0);
    assert_eq!(count("vv-desk-base/src/theme.rs", "let a = t.muted;", &names)[0], 0);

    assert_eq!(n("button(\"a\").small().ghost(); button(\"b\").small()")[1], 2);
    assert_eq!(n("fn tab() {\n    div().cursor_pointer()\n}\nfn text_link() {\n    div().cursor_pointer()\n}")[2], 1);
    assert_eq!(n("a.text_size(px(10.)); b.text_size(px(11.5)); c.text_size(px(12.)); d.text_size(px(20.)); TextStyle { font_size: px(9.), ..d }")[3], 3);

    assert_eq!(n("fn row(name: &str, cx: &App) -> Div {\n}\nfn size_row(&self) -> AnyElement {\n}\nfn fold(\n    open: bool,\n) -> impl IntoElement {\n}")[4], 3);
    assert_eq!(n("fn cursor_row(rows: &[Range<usize>]) -> usize {\n}\nfn rows(&self) -> Div {\n}\nfn open_section(s: Section, cx: &mut App) {\n}")[4], 0);
    assert_eq!(count("vv-desk-base/src/ui/row.rs", "pub fn row(name: &str) -> Div {\n}", &names)[4], 0);
}
