//! The host behind every test and the example server.

use serde_json::{Value, json};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use vv_mcp::*;

/// How long the tool `left_alone` ran until it saw that its client was gone.
pub static LEFT_ALONE_AFTER_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Has everything that the official conformance suite expects, and a few more tools for the tests here.
#[derive(Default)]
pub struct TestHost {
    notifier: OnceLock<Notifier>,
}

fn png() -> Vec<u8> {
    vec![
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89,
        0, 0, 0, 0x0d, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0, 0, 0, 0, b'I',
        b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
    ]
}

fn wav() -> Vec<u8> {
    let mut out = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0".to_vec();
    out.extend([0, 0]);
    out
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Tool {
    Tool {
        name: name.into(),
        title: name.replace('_', " "),
        description: description.into(),
        input_schema: json!({"type": "object", "properties": properties, "required": required}),
        output_schema: None,
        annotations: Annotations { read_only_hint: true, ..Default::default() },
    }
}

fn person() -> Value {
    json!({"type": "object", "properties": {"name": {"type": "string"}}, "required": ["name"]})
}

fn sampling(key: &str, prompt: &str) -> InputRequest {
    let message = json!({"role": "user", "content": {"type": "text", "text": prompt}});
    InputRequest::raw(key, "sampling/createMessage", json!({"messages": [message], "maxTokens": 100}))
}

fn text(text: impl Into<String>) -> ToolResult {
    ToolResult::text(text)
}

/// The value of one form field, or what happened instead.
fn field(answer: &Answer, name: &str) -> String {
    match answer {
        Answer::Accepted(content) => content[name].as_str().map_or_else(|| content.to_string(), str::to_owned),
        other => other.name().into(),
    }
}

fn outcome(answer: &Answer) -> String {
    let content = if let Answer::Accepted(content) = answer { content.clone() } else { json!({}) };
    format!("action={}, content={content}", answer.name())
}

/// Sleeps in small steps. False when the call was cancelled.
fn sleep(cx: &CallContext, time: Duration) -> bool {
    let end = Instant::now() + time;
    while Instant::now() < end {
        if cx.is_cancelled() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10).min(end.saturating_duration_since(Instant::now())));
    }
    !cx.is_cancelled()
}

macro_rules! ask {
    ($asked:expr) => {
        match $asked {
            Ok(answer) => answer,
            Err(pause) => return pause.into(),
        }
    };
}

impl Host for TestHost {
    fn name(&self) -> (String, String, String) {
        ("vv-mcp-test".into(), "Test server".into(), "1.0.0".into())
    }

    fn instructions(&self) -> String {
        "Tools for protocol tests.".into()
    }

    fn features(&self) -> Features {
        Features { logging: true, ..Features::default() }
    }

    fn attach(&self, notifier: Notifier) {
        let _ = self.notifier.set(notifier);
    }

    fn tools(&self) -> Vec<Tool> {
        let text = |description: &str| json!({"type": "string", "description": description});
        let plain = |name: &str| tool(name, "A tool of the conformance suite.", json!({}), &[]);
        let mut all: Vec<Tool> = [
            "test_simple_text",
            "test_image_content",
            "test_audio_content",
            "test_embedded_resource",
            "test_multiple_content_types",
            "test_tool_with_logging",
            "test_logging_tool",
            "test_tool_with_progress",
            "test_error_handling",
            "test_reconnection",
            "test_elicitation_sep1034_defaults",
            "test_elicitation_sep1330_enums",
            "test_missing_capability",
            "test_streaming_elicitation",
            "test_input_required_result_elicitation",
            "test_input_required_result_sampling",
            "test_input_required_result_list_roots",
            "test_input_required_result_request_state",
            "test_input_required_result_multiple_inputs",
            "test_input_required_result_multi_round",
            "test_input_required_result_tampered_state",
            "test_input_required_result_capabilities",
            "test_trigger_tool_change",
            "test_trigger_prompt_change",
            "test_trigger_resource_update",
            "failing_job",
            "protocol_error_job",
            "multi_input",
            "test_tool_with_task",
            "panics",
            "prints",
        ]
        .into_iter()
        .map(plain)
        .collect();
        all.push(tool("test_sampling", "Asks the client's model.", json!({"prompt": text("The prompt")}), &["prompt"]));
        all.push(tool("test_elicitation", "Asks the user.", json!({"message": text("The question")}), &["message"]));
        all.push(tool("greet", "Greets someone.", json!({"name": text("Who")}), &["name"]));
        all.push(tool("confirm_delete", "Asks in a task.", json!({"filename": text("What to delete")}), &["filename"]));
        all.push(tool("left_alone", "Waits until its client is gone.", json!({}), &[]));
        all.push(tool(
            "slow_compute",
            "Works for a while.",
            json!({"seconds": {"type": "number", "minimum": 0}, "label": text("A name for the result")}),
            &["seconds"],
        ));
        all.push(tool(
            "test_header_param",
            "Has arguments that travel in headers.",
            json!({
                "region": {"type": "string", "x-mcp-header": "Region"},
                "count": {"type": "integer", "x-mcp-header": "Count"},
                "deep": {"type": "object", "properties": {"on": {"type": "boolean", "x-mcp-header": "On"}}}
            }),
            &[],
        ));
        all.push(tool("echo", "Gives back its arguments.", json!({}), &[]));
        all.push(Tool {
            output_schema: Some(json!({"type": "object", "properties": {"sum": {"type": "number"}}, "required": ["sum"]})),
            ..tool("add", "Adds two numbers.", json!({"a": {"type": "number"}, "b": {"type": "number"}}), &["a", "b"])
        });
        all.push(Tool {
            input_schema: json!({
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "type": "object",
                "$defs": {"address": {"$anchor": "addressDef", "type": "object", "properties": {"street": {"type": "string"}, "city": {"type": "string"}}}},
                "properties": {
                    "name": {"type": "string"},
                    "address": {"$ref": "#/$defs/address"},
                    "contactMethod": {"type": "string", "enum": ["phone", "email"]},
                    "phone": {"type": "string"},
                    "email": {"type": "string"}
                },
                "allOf": [{"anyOf": [{"required": ["phone"]}, {"required": ["email"]}]}],
                "if": {"properties": {"contactMethod": {"const": "phone"}}, "required": ["contactMethod"]},
                "then": {"required": ["phone"]},
                "else": {"required": ["email"]},
                "additionalProperties": false
            }),
            ..plain("json_schema_2020_12_tool")
        });
        all
    }

    fn call(&self, name: &str, arguments: Value, cx: &CallContext) -> ToolResult {
        let argument = |key: &str| arguments[key].as_str().unwrap_or_default();
        let notifier = self.notifier.get();
        match name {
            "test_simple_text" => text("This is a simple text response for testing."),
            "test_image_content" => ToolResult { content: vec![Content::Image(png(), "image/png".into())], ..Default::default() },
            "test_audio_content" => ToolResult { content: vec![Content::Audio(wav(), "audio/wav".into())], ..Default::default() },
            "test_embedded_resource" => ToolResult {
                content: vec![Content::Embedded {
                    uri: "test://embedded-resource".into(),
                    mime: "text/plain".into(),
                    body: ResourceBody::Text("This is an embedded resource content.".into()),
                }],
                ..Default::default()
            },
            "test_multiple_content_types" => ToolResult {
                content: vec![
                    Content::Text("Multiple content types test:".into()),
                    Content::Image(png(), "image/png".into()),
                    Content::Embedded {
                        uri: "test://mixed-content-resource".into(),
                        mime: "application/json".into(),
                        body: ResourceBody::Text(json!({"test": "data", "value": 123}).to_string()),
                    },
                ],
                ..Default::default()
            },
            "test_tool_with_logging" | "test_logging_tool" => {
                for step in ["Tool execution started", "Tool processing data", "Tool execution completed"] {
                    cx.log("info", step.into());
                    std::thread::sleep(Duration::from_millis(50));
                }
                text("Tool with logging executed successfully")
            }
            "test_tool_with_progress" => {
                for step in [0.0, 50.0, 100.0] {
                    (cx.progress)(step, Some(100.0), &format!("Completed step {step} of 100"));
                    std::thread::sleep(Duration::from_millis(50));
                }
                text("Tool with progress executed successfully")
            }
            "test_error_handling" => ToolResult::error("This tool intentionally returns an error for testing"),
            "test_reconnection" => {
                // Long enough for the answer to come as an event stream.
                sleep(cx, Duration::from_millis(1300));
                text("Reconnection test completed successfully.")
            }
            "test_sampling" => match ask!(cx.ask(&sampling("answer", argument("prompt")))) {
                Answer::Accepted(reply) => text(format!("LLM response: {}", reply["content"]["text"].as_str().unwrap_or("No response"))),
                other => text(format!("LLM response: {}", other.name())),
            },
            "test_elicitation" => {
                let schema = json!({
                    "type": "object",
                    "properties": {
                        "username": {"type": "string", "description": "User's response"},
                        "email": {"type": "string", "description": "User's email address"}
                    },
                    "required": ["username", "email"]
                });
                text(format!("User response: {}", outcome(&ask!(cx.ask(&InputRequest::form("details", argument("message"), schema))))))
            }
            "test_elicitation_sep1034_defaults" => {
                let schema = json!({
                    "type": "object",
                    "properties": {
                        "name": {"type": "string", "description": "User name", "default": "John Doe"},
                        "age": {"type": "integer", "description": "User age", "default": 30},
                        "score": {"type": "number", "description": "User score", "default": 95.5},
                        "status": {"type": "string", "description": "User status", "enum": ["active", "inactive", "pending"], "default": "active"},
                        "verified": {"type": "boolean", "description": "Verification status", "default": true}
                    },
                    "required": []
                });
                let answer = ask!(cx.ask(&InputRequest::form("review", "Please review and update the form fields with defaults", schema)));
                text(format!("Elicitation completed: {}", outcome(&answer)))
            }
            "test_elicitation_sep1330_enums" => {
                let titled = |titles: [&str; 3]| -> Value {
                    titles.iter().enumerate().map(|(n, title)| json!({"const": format!("value{}", n + 1), "title": title})).collect()
                };
                let options = json!(["option1", "option2", "option3"]);
                let schema = json!({
                    "type": "object",
                    "properties": {
                        "untitledSingle": {"type": "string", "enum": options},
                        "titledSingle": {"type": "string", "oneOf": titled(["First Option", "Second Option", "Third Option"])},
                        "legacyEnum": {"type": "string", "enum": ["opt1", "opt2", "opt3"], "enumNames": ["Option One", "Option Two", "Option Three"]},
                        "untitledMulti": {"type": "array", "minItems": 1, "maxItems": 3, "items": {"type": "string", "enum": options}},
                        "titledMulti": {"type": "array", "minItems": 1, "maxItems": 3, "items": {"anyOf": titled(["First Choice", "Second Choice", "Third Choice"])}}
                    },
                    "required": []
                });
                let answer = ask!(cx.ask(&InputRequest::form("choices", "Please select options from the enum fields", schema)));
                text(format!("Elicitation completed: {}", outcome(&answer)))
            }
            "test_missing_capability" => {
                ask!(cx.require(json!({"sampling": {}})));
                text("The client can sample.")
            }
            "test_input_required_result_elicitation" | "test_streaming_elicitation" => {
                let answer = ask!(cx.ask(&InputRequest::form("user_name", "What is your name?", person())));
                text(format!("Hello, {}!", field(&answer, "name")))
            }
            "test_input_required_result_sampling" => match ask!(cx.ask(&sampling("sample_request", "What is the capital of France?"))) {
                Answer::Accepted(reply) => text(reply["content"]["text"].as_str().unwrap_or_default()),
                other => text(other.name()),
            },
            "test_input_required_result_list_roots" => match ask!(cx.ask(&InputRequest::raw("roots_request", "roots/list", json!({})))) {
                Answer::Accepted(reply) => text(format!("Roots: {}", reply["roots"])),
                other => text(other.name()),
            },
            "test_input_required_result_request_state" | "test_input_required_result_tampered_state" => {
                let schema = json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"]});
                ask!(cx.ask(&InputRequest::form("confirm", "Please confirm", schema)));
                text("state-ok integrity-ok")
            }
            "test_input_required_result_multiple_inputs" => {
                let questions = [
                    InputRequest::form("user_name", "What is your name?", person()),
                    sampling("greeting", "Generate a greeting"),
                    InputRequest::raw("client_roots", "roots/list", json!({})),
                ];
                let answers = ask!(cx.ask_all(&questions));
                text(answers.iter().map(outcome).collect::<Vec<_>>().join("; "))
            }
            "test_input_required_result_multi_round" => {
                let name = ask!(cx.ask(&InputRequest::form("step1", "Step 1: What is your name?", person())));
                let schema = json!({"type": "object", "properties": {"color": {"type": "string"}}, "required": ["color"]});
                let color = ask!(cx.ask(&InputRequest::form("step2", "Step 2: What is your favourite colour?", schema)));
                text(format!("{} likes {}", field(&name, "name"), field(&color, "color")))
            }
            "test_input_required_result_capabilities" => {
                let answers = ask!(cx.ask_all(&[InputRequest::form("user_name", "What is your name?", person()), sampling("greeting", "Generate a greeting")]));
                text(answers.iter().map(outcome).collect::<Vec<_>>().join("; "))
            }
            "test_trigger_tool_change" => {
                notifier.inspect(|n| n.tools_changed());
                text("Sent")
            }
            "test_trigger_prompt_change" => {
                notifier.inspect(|n| n.prompts_changed());
                text("Sent")
            }
            "test_trigger_resource_update" => {
                notifier.inspect(|n| (0..50).for_each(|_| n.resource_updated("test://watched-resource")));
                text("Sent")
            }
            "greet" => text(format!("Hello, {}!", argument("name"))),
            "left_alone" => {
                let start = Instant::now();
                while !cx.client_gone() && start.elapsed() < Duration::from_secs(30) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                LEFT_ALONE_AFTER_MS.store(start.elapsed().as_millis() as u64, std::sync::atomic::Ordering::SeqCst);
                text("Nobody is there")
            }
            "slow_compute" => {
                let seconds = arguments["seconds"].as_f64().unwrap_or(0.0);
                if seconds > 0.0 {
                    cx.long_running("Computing");
                }
                let start = Instant::now();
                while start.elapsed().as_secs_f64() < seconds {
                    (cx.progress)(start.elapsed().as_secs_f64(), Some(seconds), "Computing");
                    if !sleep(cx, Duration::from_millis(50).min(Duration::from_secs_f64(seconds))) {
                        return ToolResult::error("Cancelled");
                    }
                }
                text(format!("Computed {} in {seconds} s", argument("label")))
            }
            "failing_job" => {
                ask!(cx.require(json!({"extensions": {"io.modelcontextprotocol/tasks": {}}})));
                cx.long_running("Working on something that will fail");
                sleep(cx, Duration::from_millis(800));
                ToolResult::error("The job failed on purpose")
            }
            "protocol_error_job" => {
                cx.long_running("About to break");
                sleep(cx, Duration::from_millis(200));
                panic!("this tool breaks on purpose")
            }
            "confirm_delete" => {
                cx.long_running("Waiting for a confirmation");
                let answer = ask!(cx.ask(&InputRequest::confirm("confirm", &format!("Delete {}?", argument("filename")))));
                if answer.is_yes() { text(format!("Deleted {}", argument("filename"))) } else { text(format!("Kept {}", argument("filename"))) }
            }
            "multi_input" => {
                cx.long_running("Waiting for two answers");
                let schema = json!({"type": "object", "properties": {"name": {"type": "string"}, "confirm": {"type": "boolean"}}});
                let questions =
                    [InputRequest::form("first", "The first question", schema.clone()), InputRequest::form("second", "The second question", schema)];
                let answers = ask!(cx.ask_all(&questions));
                text(answers.iter().map(outcome).collect::<Vec<_>>().join("; "))
            }
            "test_tool_with_task" => {
                let answer = ask!(cx.ask(&InputRequest::form("user_name", "What is your name?", person())));
                cx.long_running("Greeting");
                sleep(cx, Duration::from_millis(300));
                text(format!("Hello, {}!", field(&answer, "name")))
            }
            "panics" => panic!("this tool breaks on purpose"),
            "prints" => {
                println!("this must not reach the client");
                text("line one\nline two \u{4e16}\u{754c} \u{1f3ac}")
            }
            "add" => ToolResult::structured(json!({"sum": arguments["a"].as_f64().unwrap_or(0.0) + arguments["b"].as_f64().unwrap_or(0.0)})),
            _ => text(arguments.to_string()),
        }
    }

    fn resources(&self) -> Vec<Resource> {
        let resource = |uri: &str, name: &str, mime: &str| Resource {
            uri: uri.into(),
            name: name.into(),
            description: format!("{name} for testing"),
            mime_type: mime.into(),
        };
        vec![
            resource("test://static-text", "Static text", "text/plain"),
            resource("test://static-binary", "Static binary", "image/png"),
            resource("test://watched-resource", "Watched resource", "text/plain"),
        ]
    }

    fn resource_templates(&self) -> Vec<ResourceTemplate> {
        vec![ResourceTemplate {
            uri_template: "test://template/{id}/data".into(),
            name: "Template data".into(),
            description: "Data for one id".into(),
            mime_type: "application/json".into(),
        }]
    }

    fn read(&self, uri: &str) -> Option<(String, ResourceBody)> {
        let text = |text: &str| Some(("text/plain".to_owned(), ResourceBody::Text(text.into())));
        match uri {
            "test://static-text" => text("This is the content of the static text resource."),
            "test://static-binary" => Some(("image/png".into(), ResourceBody::Bytes(png()))),
            "test://watched-resource" => text("Watched resource content"),
            _ => {
                let id = uri.strip_prefix("test://template/")?.strip_suffix("/data")?;
                let data = json!({"id": id, "templateTest": true, "data": format!("Data for ID: {id}")});
                Some(("application/json".into(), ResourceBody::Text(data.to_string())))
            }
        }
    }

    fn prompts(&self) -> Vec<Prompt> {
        let prompt = |name: &str, arguments: &[&str]| Prompt {
            name: name.into(),
            title: name.replace('_', " "),
            description: "A prompt of the conformance suite".into(),
            arguments: arguments.iter().map(|a| PromptArgument { name: (*a).into(), description: format!("The value of {a}"), required: true }).collect(),
        };
        vec![
            prompt("test_simple_prompt", &[]),
            prompt("test_prompt_with_arguments", &["arg1", "arg2"]),
            prompt("test_prompt_with_embedded_resource", &["resourceUri"]),
            prompt("test_prompt_with_image", &[]),
            prompt("test_input_required_result_prompt", &[]),
        ]
    }

    fn prompt(&self, name: &str, arguments: &Value) -> Result<Vec<(String, String)>, String> {
        let text = match name {
            "test_simple_prompt" => "This is a simple prompt for testing.".to_owned(),
            _ => format!(
                "Prompt with arguments: arg1='{}', arg2='{}'",
                arguments["arg1"].as_str().unwrap_or_default(),
                arguments["arg2"].as_str().unwrap_or_default()
            ),
        };
        Ok(vec![("user".into(), text)])
    }

    fn prompt_content(&self, name: &str, arguments: &Value, cx: &CallContext) -> Result<Vec<(String, Content)>, String> {
        let user = |content: Content| ("user".to_owned(), content);
        Ok(match name {
            "test_prompt_with_embedded_resource" => vec![
                user(Content::Embedded {
                    uri: arguments["resourceUri"].as_str().unwrap_or_default().into(),
                    mime: "text/plain".into(),
                    body: ResourceBody::Text("Embedded resource content for testing.".into()),
                }),
                user(Content::Text("Please process the embedded resource above.".into())),
            ],
            "test_prompt_with_image" => {
                vec![user(Content::Image(png(), "image/png".into())), user(Content::Text("Please analyze the image above.".into()))]
            }
            "test_input_required_result_prompt" => {
                let schema = json!({"type": "object", "properties": {"context": {"type": "string"}}, "required": ["context"]});
                let answer = cx.ask(&InputRequest::form("user_context", "What context should the prompt use?", schema))?;
                vec![user(Content::Text(format!("Use this context: {}", field(&answer, "context"))))]
            }
            _ => self.prompt(name, arguments)?.into_iter().map(|(role, text)| (role, Content::Text(text))).collect(),
        })
    }

    fn complete(&self, _reference: &str, argument: &str, prefix: &str) -> Vec<String> {
        match argument {
            "arg1" => ["paris", "park", "party"].iter().filter(|v| v.starts_with(prefix)).map(|v| (*v).to_owned()).collect(),
            "id" => (1..=250).map(|n| n.to_string()).filter(|n| n.starts_with(prefix)).collect(),
            _ => vec![],
        }
    }
}
