//! The MCP server: one JSON message per line on the input, the answers on the output.

use std::io::{self, BufRead, Read, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};

use crate::tools::{self, Reply, ToolError, Tools, Workspace};
use crate::{bridge, paths};

/// Newest first.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const MAX_LINE: u64 = 32 * 1024 * 1024;
const INSTRUCTIONS: &str = "Tools for vo.uy Design files (.vouydesign). Read design_guide once. Make a file with design_create, or with design_import from a web page or a Figma file. \
     Start with design_blocks or design_write, look at the preview, then run design_review. Use design_batch for many small changes. Every answer has a revision. Pass it as expect_revision so that a change by someone else is noticed.";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const NO_METHOD: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// What a client can call.
pub trait Host {
    fn instructions(&self) -> String;
    fn list(&self) -> Vec<tools::Tool>;
    /// `None` when there is no such tool.
    fn call(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>>;
}

impl Host for Tools {
    fn instructions(&self) -> String {
        INSTRUCTIONS.into()
    }

    fn list(&self) -> Vec<tools::Tool> {
        tools::list()
    }

    fn call(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        Tools::call(self, name, args)
    }
}

/// Serves until the input ends.
pub fn serve(tools: &impl Host, mut input: impl BufRead, mut output: impl Write) -> io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input).take(MAX_LINE + 1).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let answer = if line.len() as u64 > MAX_LINE {
            if !line.ends_with(b"\n") {
                skip_line(&mut input)?;
            }
            Some(error(Value::Null, INVALID_REQUEST, "The message is larger than 32 MiB."))
        } else if line.iter().all(u8::is_ascii_whitespace) {
            None
        } else {
            match serde_json::from_slice(&line) {
                Ok(message) => answer(tools, &message),
                Err(e) => Some(error(Value::Null, PARSE_ERROR, &format!("The message is not valid JSON: {e}."))),
            }
        };
        if let Some(answer) = answer {
            let mut bytes = serde_json::to_vec(&answer)?;
            bytes.push(b'\n');
            output.write_all(&bytes)?;
            output.flush()?;
        }
    }
}

fn skip_line(input: &mut impl BufRead) -> io::Result<()> {
    loop {
        let part = input.fill_buf()?;
        if part.is_empty() {
            return Ok(());
        }
        let end = part.iter().position(|b| *b == b'\n');
        let used = end.map_or(part.len(), |i| i + 1);
        input.consume(used);
        if end.is_some() {
            return Ok(());
        }
    }
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// The answer to one message. Notifications and answers from the client get none.
fn answer(tools: &impl Host, message: &Value) -> Option<Value> {
    let id = message.get("id").filter(|id| id.is_string() || id.is_number()).cloned();
    let Some(method) = message["method"].as_str() else {
        let is_answer = id.is_some() && (message.get("result").is_some() || message.get("error").is_some());
        return (!is_answer).then(|| error(id.unwrap_or(Value::Null), INVALID_REQUEST, "The message is not a request."));
    };
    let Some(id) = id else {
        // A request must have a usable id. Without the field it is a notification.
        return message.get("id").map(|_| error(Value::Null, INVALID_REQUEST, "The id must be a text or a number."));
    };
    let params = &message["params"];
    let result = match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            json!({
                "protocolVersion": VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]),
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "vouy-design", "title": "vo.uy Design", "version": bridge::VERSION},
                "instructions": tools.instructions()
            })
        }
        "ping" => json!({}),
        "tools/list" => {
            let tool = |t: tools::Tool| json!({"name": t.name, "description": t.description, "inputSchema": t.schema, "annotations": {"readOnlyHint": t.read_only, "openWorldHint": false}});
            json!({"tools": tools.list().into_iter().map(tool).collect::<Vec<_>>()})
        }
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Some(error(id, INVALID_PARAMS, "The name of the tool is missing."));
            };
            let empty = json!({});
            let args = params.get("arguments").filter(|a| !a.is_null()).unwrap_or(&empty);
            // Files are written in one go at the end, so a panic before that changes nothing.
            let done = catch_unwind(AssertUnwindSafe(|| tools.call(name, args)));
            match done
                .unwrap_or_else(|_| Some(Err(ToolError("The tool failed because of an error in vo.uy Design. Read the file again before you go on.".into()))))
            {
                Some(result) => tool_result(result),
                None => return Some(error(id, INVALID_PARAMS, &format!("There is no tool \"{name}\"."))),
            }
        }
        _ => return Some(error(id, NO_METHOD, &format!("There is no method \"{method}\"."))),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn tool_result(result: Result<Reply, ToolError>) -> Value {
    match result {
        Ok(Reply { data, image }) => {
            let mut content = vec![json!({"type": "text", "text": data.to_string()})];
            content.extend(image.map(|png| json!({"type": "image", "mimeType": "image/png", "data": BASE64.encode(png)})));
            json!({"content": content, "structuredContent": data, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true}),
    }
}

/// The workspace for the given folders. Without any it is the current folder,
/// unless that is the home folder or a whole disk.
pub fn workspace(roots: Vec<PathBuf>) -> Result<Workspace, ToolError> {
    if let Some(missing) = roots.iter().find(|r| !r.is_dir()) {
        return Err(ToolError(format!("{} is not a folder.", missing.display())));
    }
    if roots.is_empty() {
        let fallback = paths::documents_dir().join("vo.uy Design");
        return Workspace::new(vec![default_root(std::env::current_dir().ok(), std::env::home_dir(), fallback)]);
    }
    Workspace::new(roots)
}

fn default_root(current: Option<PathBuf>, home: Option<PathBuf>, fallback: PathBuf) -> PathBuf {
    let real = |p: &Path| p.canonicalize().ok();
    match current.as_deref().and_then(real) {
        Some(dir) if dir.parent().is_some() && home.as_deref().and_then(real).as_ref() != Some(&dir) => dir,
        _ => fallback,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::tests::TempDir;

    fn talk(input: &[u8]) -> Vec<Value> {
        let dir = TempDir::new();
        let tools = Tools::with_journal(Workspace::new(vec![dir.path.clone()]).unwrap(), dir.join("undo"));
        let mut out = Vec::new();
        serve(&tools, input, &mut out).unwrap();
        out.split(|b| *b == b'\n').filter(|l| !l.is_empty()).map(|l| serde_json::from_slice(l).unwrap()).collect()
    }

    #[test]
    fn versions_are_agreed_on() {
        for (asked, given) in
            [("2025-06-18", "2025-06-18"), ("2025-03-26", "2025-03-26"), ("2025-11-25", "2025-11-25"), ("2099-01-01", "2025-11-25"), ("", "2025-11-25")]
        {
            let line = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": asked}}).to_string();
            assert_eq!(talk(line.as_bytes())[0]["result"]["protocolVersion"], given);
        }
    }

    #[test]
    fn odd_messages_get_the_right_answer_or_none() {
        let code = |line: &str| talk(line.as_bytes()).first().map(|a| a["error"]["code"].as_i64());
        assert_eq!(code("{\"method\":\"notifications/initialized\"}"), None);
        assert_eq!(code("{\"id\":3,\"result\":{}}"), None);
        assert_eq!(code("  \r\n"), None);
        assert_eq!(code("{oops"), Some(Some(PARSE_ERROR)));
        assert_eq!(code("[]"), Some(Some(INVALID_REQUEST)));
        assert_eq!(code("{\"id\":{},\"method\":\"ping\"}"), Some(Some(INVALID_REQUEST)));
        assert_eq!(code("{\"id\":1,\"method\":\"nope\"}"), Some(Some(NO_METHOD)));
        assert_eq!(code("{\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"nope\"}}"), Some(Some(INVALID_PARAMS)));
        assert_eq!(code("{\"id\":1,\"method\":\"tools/call\"}"), Some(Some(INVALID_PARAMS)));
    }

    #[test]
    fn a_line_that_is_too_long_is_skipped() {
        let mut input = vec![b'x'; MAX_LINE as usize + 5000];
        input.extend_from_slice(b"\n{\"id\":7,\"method\":\"ping\"}\n");
        let answers = talk(&input);
        assert_eq!(answers[0]["error"]["code"], INVALID_REQUEST);
        assert_eq!((answers.len(), &answers[1]["id"]), (2, &json!(7)));
    }

    #[test]
    fn schemas_fit_what_clients_take() {
        for t in tools::list() {
            assert_eq!(t.schema["type"], "object", "{}", t.name);
            assert!(t.schema.to_string().len() < 64 * 1024 && t.description.len() < 1024, "{}", t.name);
        }
    }

    #[test]
    fn the_home_folder_is_never_the_default() {
        let dir = TempDir::new();
        let (home, project) = (dir.join("home"), dir.join("project"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let pick = |current: &Path| default_root(Some(current.into()), Some(home.clone()), "/docs".into());
        assert_eq!(pick(&project), project.canonicalize().unwrap());
        assert_eq!(pick(&home), Path::new("/docs"));
        assert_eq!(pick(Path::new("/")), Path::new("/docs"));
        assert_eq!(pick(&dir.join("gone")), Path::new("/docs"));
    }
}
