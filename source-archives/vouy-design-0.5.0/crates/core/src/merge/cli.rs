//! `diff`, `merge` and `git-setup` on the command line.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::json;
use vds_doc::Document;

use super::{compare, merge, outline, related};
use crate::file::{self, FileError};

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Diff { old: PathBuf, new: PathBuf, json: bool },
    Text(PathBuf),
    Merge { base: PathBuf, ours: PathBuf, theirs: PathBuf, to: PathBuf, overwrite: bool },
    GitSetup,
}

const GIT: &str = "\
Git can show what changed in design files and merge them. Nothing was changed. To turn it on:

1. Put this line into the file .gitattributes of the project:

*.vouydesign diff=vouydesign merge=vouydesign

2. Run these commands in the project:

git config diff.vouydesign.textconv \"vouy-design diff --text\"
git config diff.vouydesign.cachetextconv true
git config merge.vouydesign.name \"vo.uy Design\"
git config merge.vouydesign.driver \"vouy-design merge %O %A %B -o %A --overwrite\"

vouy-design has to be found by the shell. Otherwise use its full path in these commands.
With a conflict the file has your side, Git says so, and the command lists what differs.
";

/// Reads what follows `name`. The error is a sentence.
pub fn parse(name: &str, args: &[OsString]) -> Result<Command, String> {
    let (mut files, mut to, mut overwrite, mut json, mut text) = (Vec::new(), None, false, false, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match (name, arg.to_str()) {
            ("merge", Some("-o" | "--to")) => match args.next().filter(|v| !v.is_empty()) {
                Some(path) if to.is_none() => to = Some(PathBuf::from(path)),
                _ => return Err("-o needs one file.".into()),
            },
            ("merge", Some("--overwrite")) => overwrite = true,
            ("diff", Some("--json")) => json = true,
            ("diff", Some("--text")) => text = true,
            (_, Some(a)) if a.starts_with('-') => return Err(format!("{name} does not know \"{a}\".")),
            _ => files.push(PathBuf::from(arg)),
        }
    }
    match (name, files.as_slice(), to) {
        ("diff", [file], None) if text && !json => Ok(Command::Text(file.clone())),
        ("diff", [old, new], None) if !text => Ok(Command::Diff { old: old.clone(), new: new.clone(), json }),
        ("diff", ..) => Err("diff needs two files, or --text and one file.".into()),
        ("merge", [base, ours, theirs], Some(to)) => Ok(Command::Merge { base: base.clone(), ours: ours.clone(), theirs: theirs.clone(), to, overwrite }),
        ("merge", ..) => Err("merge needs three files, the common earlier one first, and -o.".into()),
        (_, [], None) => Ok(Command::GitSetup),
        _ => Err(format!("{name} takes no arguments.")),
    }
}

fn load(path: &Path) -> Result<Document, String> {
    file::load(path).map(|l| l.doc).map_err(|e| format!("{}: {e}", path.display()))
}

/// Runs a command. Returns what to print and the exit code, which is 1 after a merge with conflicts.
pub fn run(command: Command) -> Result<(String, i32), String> {
    match command {
        Command::GitSetup => Ok((GIT.into(), 0)),
        Command::Text(path) => Ok((outline(&load(&path)?), 0)),
        Command::Diff { old, new, json } => {
            let diff = compare(&load(&old)?, &load(&new)?);
            if !json {
                return Ok((diff.text(), 0));
            }
            let pages: Vec<_> = diff.pages.iter().map(|(id, name)| json!({"id": id.0, "name": name})).collect();
            let all = json!({"same_file": diff.related, "pages": pages, "changes": diff.changes.iter().map(super::Change::json).collect::<Vec<_>>()});
            serde_json::to_string_pretty(&all).map(|text| (text, 0)).map_err(|e| e.to_string())
        }
        Command::Merge { base, ours, theirs, to, overwrite } => {
            let empty = std::fs::metadata(&base).is_ok_and(|m| m.is_file() && m.len() == 0);
            let (o, t) = (load(&ours)?, load(&theirs)?);
            // Git hands over an empty file when both sides added the design.
            let b = if empty { None } else { Some(load(&base)?) };
            let b = match b {
                Some(b) if related(&b, &o) && related(&b, &t) => b,
                _ => return Err("These files do not come from one earlier version, so they cannot be merged. Nothing was written.".into()),
            };
            let made = merge(&b, &o, &t, &BTreeSet::new());
            let bytes = file::encode(&made.doc).map_err(|e| e.to_string())?;
            file::write_atomic(&to, &bytes, overwrite).map_err(|e| match e {
                FileError::Exists => format!("{} already exists. Use --overwrite to replace it.", to.display()),
                e => format!("{}: {e}", to.display()),
            })?;
            if made.conflicts.is_empty() {
                return Ok((format!("{}: merged.", to.display()), 0));
            }
            let mut text = format!("{}: merged. Conflicts: {}. The file has ours for each of them.", to.display(), made.conflicts.len());
            for c in &made.conflicts {
                text.push_str("\n  ");
                text.push_str(&c.sentence());
            }
            Ok((text, 1))
        }
    }
}
