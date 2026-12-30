//! Running a plugin, which is one undo step however much it changes.

use serde_json::{Value, json};
use vds_doc::NodeId;

use crate::editor::{EditError, EditResult, Editor};
use crate::plugins::Grant;
use crate::plugins::script::{Host, Limits, Program};
use crate::tools::{OPERATIONS, Operation, Workspace, apply, row};

const MAX_CHANGES: usize = 2000;
/// Layers that one run may add.
const MAX_ADDED: usize = 20_000;
/// Letters of text that one run may add to the document.
const MAX_TEXT_ADDED: usize = 20_000_000;
const MAX_FILE: usize = 1024 * 1024;
const READ: [&str; 5] = ["txt", "csv", "json", "md", "svg"];
const WRITE: [&str; 4] = ["txt", "csv", "json", "md"];

#[derive(Debug, Default, PartialEq)]
pub struct PluginReport {
    /// What the script printed.
    pub printed: Vec<String>,
    pub changed: bool,
}

struct Sandbox<'a> {
    editor: &'a mut Editor,
    files: Option<Workspace>,
    write: bool,
    changes: usize,
    layers: usize,
    text: usize,
}

fn text_size(e: &Editor) -> usize {
    e.doc.nodes.values().filter_map(|n| n.kind.any_text()).map(|t| t.content.len()).sum()
}

fn id_of(v: Option<&Value>) -> Result<NodeId, String> {
    v.and_then(Value::as_u64).map(NodeId).ok_or_else(|| "A layer id is a whole number.".into())
}

impl Sandbox<'_> {
    fn layer(&self, id: NodeId) -> Result<Value, String> {
        let mut out = row(self.editor, id).ok_or_else(|| format!("There is no layer {}.", id.0))?;
        if let Some(t) = self.editor.doc.get(id).and_then(|n| n.kind.any_text()) {
            out.insert("text".into(), json!(t.content));
        }
        Ok(Value::Object(out))
    }

    fn files(&self) -> Result<&Workspace, String> {
        self.files.as_ref().ok_or_else(|| "This plugin has not been allowed to use any files.".into())
    }

    fn change(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.changes += 1;
        if self.changes > MAX_CHANGES {
            return Err(format!("A plugin can make at most {MAX_CHANGES} changes in one run."));
        }
        let reads = args.get("source").is_some() || (name == "site" && args["action"] == "read_again");
        // An address that a form sends its answers to would let a plugin reach the network later.
        if args.get("send_to").is_some() {
            return Err("A plugin cannot set where a form sends its answers.".into());
        }
        let files = match &self.files {
            Some(f) => f.clone(),
            None if reads => return Err("This plugin has not been allowed to use any files.".into()),
            None => Workspace::new(vec![std::env::temp_dir().join("vouy-no-files")]).map_err(|e| e.to_string())?,
        };
        let op = Operation::parse(name, args, &files).map_err(|e| e.to_string())?;
        let done = apply(self.editor, &op).map_err(|e| e.to_string())?;
        if self.editor.doc.nodes.len() > self.layers + MAX_ADDED {
            return Err(format!("A plugin can add at most {MAX_ADDED} layers in one run."));
        }
        if matches!(name, "add" | "update" | "arrange" | "find" | "repeat" | "component") && text_size(self.editor) > self.text + MAX_TEXT_ADDED {
            return Err("The plugin added too much text.".into());
        }
        Ok(Value::Array(done.ids.iter().map(|id| json!(id.0)).collect()))
    }
}

impl Host for Sandbox<'_> {
    fn call(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        let first = args.first();
        let ids = |list: &[NodeId]| Value::Array(list.iter().map(|id| json!(id.0)).collect());
        Some(match name {
            "selection" => Ok(ids(self.editor.selection())),
            "page" => Ok(json!(self.editor.page().0)),
            "pages_list" => Ok(ids(&self.editor.doc.pages)),
            "layers" => match first {
                None => Ok(ids(&self.editor.page_node().children)),
                some => id_of(some).and_then(|id| self.editor.node(id).map(|n| ids(&n.children)).map_err(|e| e.to_string())),
            },
            "layer" => id_of(first).and_then(|id| self.layer(id)),
            "read_file" => first.and_then(Value::as_str).ok_or_else(|| "read_file takes a file name.".to_string()).and_then(|path| {
                let bytes = self.files()?.read(path, &READ, MAX_FILE).map_err(|e| e.to_string())?;
                String::from_utf8(bytes).map(Value::String).map_err(|_| format!("{path} is not a text file in UTF-8."))
            }),
            "write_file" => match (first.and_then(Value::as_str), args.get(1).and_then(Value::as_str)) {
                (Some(path), Some(text)) if text.len() <= MAX_FILE => self.files().and_then(|files| {
                    if !self.write {
                        return Err("This plugin may read files but not change them.".into());
                    }
                    files.write(path, &WRITE, text.as_bytes(), true).map(|_| Value::Null).map_err(|e| e.to_string())
                }),
                _ => Err("write_file takes a file name and a text of at most 1 MB.".into()),
            },
            name if OPERATIONS.contains(&name) => match first {
                Some(map @ Value::Object(_)) => self.change(name, map),
                _ => Err(format!("{name} takes one map of values.")),
            },
            _ => return None,
        })
    }
}

impl Editor {
    /// Runs a plugin. Everything it changes is one undo step, and nothing changes when it fails.
    pub fn run_plugin(&mut self, program: &Program, grant: Option<&Grant>, limits: Limits) -> EditResult<PluginReport> {
        let files = match grant {
            Some(g) => Some(Workspace::new(vec![g.folder.clone()]).map_err(|e| EditError::invalid(e.to_string()))?),
            None => None,
        };
        let write = grant.is_some_and(|g| g.write);
        let before = self.state();
        let printed = self.one_step(|editor| {
            let (layers, text) = (editor.doc.nodes.len(), text_size(editor));
            let mut sandbox = Sandbox { editor, files, write, changes: 0, layers, text };
            program.run(&mut sandbox, limits).map_err(|e| EditError::invalid(e.to_string()))
        })?;
        Ok(PluginReport { printed, changed: self.state() != before })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use super::*;
    use crate::file::tests::TempDir;

    fn run(e: &mut Editor, source: &str, grant: Option<&Grant>) -> EditResult<PluginReport> {
        let limits = Limits { time: Duration::from_secs(20), ..Default::default() };
        e.run_plugin(&Program::parse(source).unwrap(), grant, limits)
    }

    #[test]
    fn a_run_is_one_undo_step_and_a_failed_one_changes_nothing() {
        let mut e = Editor::blank("Test");
        let made = run(
            &mut e,
            "for i in range(3) { add({kind: 'rectangle', x: i * 10.5, y: 0, w: 8, h: 8}); }\n\
             for id in layers() { update({ids: [id], x: round(layer(id).x)}); } print(len(layers()));",
            None,
        )
        .unwrap();
        assert_eq!((made.printed.as_slice(), made.changed), (&["3".to_string()][..], true));
        assert!(e.undo().unwrap());
        assert!(e.page_node().children.is_empty() && !e.can_undo());

        let failed = run(&mut e, "add({kind: 'ellipse'});\nupdate({ids: [999999], x: 1});", None).unwrap_err();
        assert!(failed.to_string().starts_with("Line 2"), "{failed}");
        assert!(e.page_node().children.is_empty() && !e.can_undo());
        let looped = e.run_plugin(
            &Program::parse("add({kind: 'ellipse'}); while true {}").unwrap(),
            None,
            Limits { time: Duration::from_millis(100), ..Default::default() },
        );
        assert!(looped.is_err() && e.page_node().children.is_empty());
    }

    #[test]
    fn files_and_addresses_need_a_grant() {
        let dir = TempDir::new();
        fs::create_dir_all(dir.join("open")).unwrap();
        fs::write(dir.join("open/names.txt"), "Ada").unwrap();
        fs::write(dir.join("secret.txt"), "no").unwrap();
        let mut e = Editor::blank("Test");
        for bad in [
            "read_file('names.txt');",
            "add({kind: 'image', source: 'a.png'});",
            "write_file('a.txt', 'x');",
            "system('ls');",
            "site({action: 'form', send_to: 'https://x.test'});",
        ] {
            assert!(run(&mut e, bad, None).is_err(), "{bad}");
        }
        let grant = Grant { folder: dir.join("open"), write: false };
        assert_eq!(run(&mut e, "print(read_file('names.txt'));", Some(&grant)).unwrap().printed, ["Ada"]);
        let outside = dir.join("secret.txt").display().to_string().replace('\\', "/");
        for bad in ["read_file('../secret.txt');".to_string(), format!("read_file('{outside}');"), "write_file('a.txt', 'x');".into()] {
            assert!(run(&mut e, &bad, Some(&grant)).is_err(), "{bad}");
        }
        let grant = Grant { folder: dir.join("open"), write: true };
        run(&mut e, "write_file('a.txt', 'x');", Some(&grant)).unwrap();
        assert_eq!(fs::read_to_string(dir.join("open/a.txt")).unwrap(), "x");
    }
}
