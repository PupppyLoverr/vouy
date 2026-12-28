//! `vouy-design tokens`: design tokens out of a file and into it.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::{CliError, is_option, lines, load, usage, write};
use crate::editor::Editor;
use crate::file;
use crate::ops::{TokenChange, TokenPlan, TokenTarget};
use crate::tokens::{self, Format, MAX_BYTES, TokenError};
use crate::tools::ToolError;

#[derive(Clone, Debug, PartialEq)]
pub enum TokensCommand {
    Export {
        file: PathBuf,
        to: PathBuf,
        format: Option<Format>,
        overwrite: bool,
    },
    Import {
        file: PathBuf,
        source: PathBuf,
        target: TokenTarget,
        /// Without it the changes are only listed.
        apply: bool,
    },
}

pub(super) fn parse(args: &[OsString]) -> Result<TokensCommand, CliError> {
    let (import, args) = match args.split_first() {
        Some((a, rest)) if a == "export" => (false, rest),
        Some((a, rest)) if a == "import" => (true, rest),
        _ => return usage("tokens needs export or import."),
    };
    let (mut files, mut flag) = (Vec::new(), false);
    let (mut to, mut format, mut collection, mut mode) = (None, None, None, None);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let name = arg.to_string_lossy();
        let slot = match name.as_ref() {
            "--overwrite" if !import => {
                flag = true;
                continue;
            }
            "--apply" if import => {
                flag = true;
                continue;
            }
            "--to" if !import => &mut to,
            "--format" if !import => &mut format,
            "--collection" if import => &mut collection,
            "--mode" if import => &mut mode,
            _ if is_option(arg) => return usage(format!("tokens {} does not know \"{name}\".", if import { "import" } else { "export" })),
            _ => {
                files.push(PathBuf::from(arg));
                continue;
            }
        };
        let Some(value) = args.next().filter(|v| !v.is_empty()) else { return usage(format!("{name} needs a value.")) };
        if slot.replace(value.clone()).is_some() {
            return usage(format!("{name} is given twice."));
        }
    }
    if import {
        let Ok([file, source]) = <[PathBuf; 2]>::try_from(files) else { return usage("tokens import needs a design file and a file of tokens.") };
        let text = |v: Option<OsString>| v.map(|v| v.to_string_lossy().into_owned());
        return Ok(TokensCommand::Import { file, source, target: TokenTarget { collection: text(collection), mode: text(mode) }, apply: flag });
    }
    let (Ok([file]), Some(to)) = (<[PathBuf; 1]>::try_from(files), to) else { return usage("tokens export needs a file and --to.") };
    let format = match format {
        None => None,
        Some(f) => match f.to_str().and_then(Format::named) {
            Some(f) => Some(f),
            None => return usage(format!("--format must be one of {}.", Format::NAMES.join(", "))),
        },
    };
    Ok(TokensCommand::Export { file, to: to.into(), format, overwrite: flag })
}

pub(super) fn run(command: &TokensCommand) -> Result<String, ToolError> {
    match command {
        TokensCommand::Export { file, to, format, overwrite } => {
            let format = format.or_else(|| to.file_name().and_then(|n| Format::of_file(&n.to_string_lossy())));
            let Some(format) = format else { return Err(ToolError(format!("{} must end in .json, .css or .md.", to.display()))) };
            let (doc, _) = load(file)?;
            let made = tokens::export(&doc, format)?;
            write(to, made.text.as_bytes(), *overwrite)?;
            Ok(format!("{}: {} bytes.{}", to.display(), made.text.len(), lines(&made.notes)))
        }
        TokensCommand::Import { file, source, target, apply } => import(file, source, target, *apply),
    }
}

fn import(path: &Path, source: &Path, target: &TokenTarget, apply: bool) -> Result<String, ToolError> {
    let failed = |path: &Path, e: &dyn std::fmt::Display| ToolError(format!("{}: {e}", path.display()));
    let mut bytes = Vec::new();
    let open = std::fs::File::open(source).map_err(|e| failed(source, &file::FileError::read(e)))?;
    open.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes).map_err(|e| failed(source, &file::FileError::read(e)))?;
    let given = tokens::read(&bytes).map_err(|e: TokenError| failed(source, &e))?;
    let loaded = file::load(path).map_err(|e| failed(path, &e))?;
    let mut e = Editor::open(loaded.doc);
    let plan = if apply { e.import_tokens(&given, target)? } else { e.compare_tokens(&given, target)? };
    let end = match (plan.changes(), apply) {
        (false, _) => "Nothing to change.".into(),
        (true, false) => "Nothing is changed yet. Use --apply to do it.".into(),
        (true, true) => {
            let bytes = file::encode(&e.doc).map_err(|e| failed(path, &e))?;
            file::save(path, &bytes, Some(&loaded.stamp)).map_err(|e| failed(path, &e))?;
            format!("{} is saved.", path.display())
        }
    };
    Ok(format!("{}{end}{}", list(&plan), lines(&plan.notes)))
}

fn list(plan: &TokenPlan) -> String {
    let mut out = String::new();
    for (change, word) in [(TokenChange::Added, "Added"), (TokenChange::Changed, "Changed"), (TokenChange::Missing, "Not in the tokens")] {
        let own: Vec<_> = plan.rows.iter().filter(|r| r.change == change).collect();
        if !own.is_empty() {
            out.push_str(&format!("{word}: {}\n", own.len()));
        }
        for r in own {
            let detail = if r.detail.is_empty() { String::new() } else { format!(": {}", r.detail) };
            out.push_str(&format!("  {} {}{detail}\n", r.what, r.name));
        }
    }
    out.push_str(&format!("The same: {}\n", plan.same));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::testing::editor;
    use vds_doc::{Color, VariableKind, VariableValue};

    fn args(list: &[&str]) -> Result<TokensCommand, CliError> {
        parse(&list.iter().map(OsString::from).collect::<Vec<_>>())
    }

    #[test]
    fn wrong_use_is_explained() {
        for bad in [
            &[][..],
            &["export", "a"],
            &["export", "a", "--to"],
            &["export", "a", "--to", "b", "--format", "xml"],
            &["export", "a", "--to", "b", "--apply"],
            &["import", "a"],
            &["import", "a", "b", "c"],
            &["import", "a", "b", "--mode", "x", "--mode", "y"],
        ] {
            assert!(matches!(args(bad), Err(CliError::Usage(_))), "{bad:?}");
        }
    }

    #[test]
    fn tokens_go_out_and_come_in_after_a_look() {
        let dir = file::tests::TempDir::new();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        let mut e = editor();
        let c = e.add_variable_collection("Brand").unwrap();
        e.add_variable(&c, "ink", VariableKind::Color, Some(VariableValue::Color(Color::rgb(1, 2, 3)))).unwrap();
        std::fs::write(at("a.vouydesign"), file::encode(&e.doc).unwrap()).unwrap();
        std::fs::write(at("b.vouydesign"), file::encode(&editor().doc).unwrap()).unwrap();
        let go = |list: &[&str]| run(&args(list).unwrap()).map_err(|e| e.0);
        go(&["export", &at("a.vouydesign"), "--to", &at("t.json")]).unwrap();
        assert!(go(&["export", &at("a.vouydesign"), "--to", &at("t.json")]).unwrap_err().contains("--overwrite"));
        assert!(go(&["export", &at("a.vouydesign"), "--to", &at("t.txt")]).unwrap_err().contains(".json"));
        go(&["export", &at("a.vouydesign"), "--to", &at("t.css"), "--format", "tailwind"]).unwrap();
        assert!(std::fs::read_to_string(at("t.css")).unwrap().starts_with("@theme {"));

        let before = std::fs::read(at("b.vouydesign")).unwrap();
        let said = go(&["import", &at("b.vouydesign"), &at("t.json")]).unwrap();
        assert!(said.contains("variable ink: #010203") && said.contains("--apply"), "{said}");
        assert_eq!(std::fs::read(at("b.vouydesign")).unwrap(), before);
        go(&["import", &at("b.vouydesign"), &at("t.json"), "--apply"]).unwrap();
        assert_eq!(file::load(Path::new(&at("b.vouydesign"))).unwrap().doc.variables.len(), 1);
        assert!(go(&["import", &at("b.vouydesign"), &at("t.json"), "--apply"]).unwrap().contains("Nothing to change."));
    }
}
