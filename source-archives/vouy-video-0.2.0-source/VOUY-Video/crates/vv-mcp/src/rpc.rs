//! JSON-RPC messages, protocol versions and error codes.

use serde_json::{Map, Value, json};

pub const PARSE: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;
pub const INTERNAL: i64 = -32603;
pub const LEGACY_RESOURCE_NOT_FOUND: i64 = -32002;
pub const HEADER_MISMATCH: i64 = -32020;
pub const MISSING_CAPABILITY: i64 = -32021;
pub const UNSUPPORTED_VERSION: i64 = -32022;

pub const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
pub const META_CLIENT: &str = "io.modelcontextprotocol/clientInfo";
pub const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";
pub const META_LOG_LEVEL: &str = "io.modelcontextprotocol/logLevel";
pub const META_SUBSCRIPTION: &str = "io.modelcontextprotocol/subscriptionId";
pub const TASKS: &str = "io.modelcontextprotocol/tasks";

/// Protocol revisions, oldest first, so that they can be compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    V2024_11,
    V2025_03,
    V2025_06,
    V2025_11,
    V2026_07,
}

pub const MODERN: &str = "2026-07-28";

impl Version {
    pub fn as_str(self) -> &'static str {
        match self {
            Version::V2024_11 => "2024-11-05",
            Version::V2025_03 => "2025-03-26",
            Version::V2025_06 => "2025-06-18",
            Version::V2025_11 => "2025-11-25",
            Version::V2026_07 => MODERN,
        }
    }

    pub fn legacy(text: &str) -> Option<Version> {
        [Version::V2024_11, Version::V2025_03, Version::V2025_06, Version::V2025_11].into_iter().find(|v| v.as_str() == text)
    }

    pub fn is_modern(self) -> bool {
        self == Version::V2026_07
    }
}

/// A JSON-RPC error on its way to the client.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl Fault {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Fault { code, message: message.into(), data: None }
    }

    pub fn params(message: impl Into<String>) -> Self {
        Fault::new(INVALID_PARAMS, message)
    }

    pub fn with(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn body(&self) -> Value {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(data) = &self.data {
            error["data"] = data.clone();
        }
        error
    }

    pub fn message(&self, id: Option<&Value>) -> Value {
        let mut message = json!({"jsonrpc": "2.0", "error": self.body()});
        if let Some(id) = id {
            message["id"] = id.clone();
        }
        message
    }

    pub fn missing_capability(required: Value) -> Self {
        Fault::new(MISSING_CAPABILITY, "The client did not declare a capability that this request needs").with(json!({"requiredCapabilities": required}))
    }
}

pub fn method_not_found(method: &str) -> Fault {
    Fault::new(METHOD_NOT_FOUND, format!("Method not found: {}", clip(method, 100)))
}

pub fn id_in_use() -> Fault {
    Fault::new(INVALID_REQUEST, "This id belongs to a request that is still open")
}

pub fn response(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

pub fn notification(method: &str, params: Option<Value>) -> Value {
    let mut message = json!({"jsonrpc": "2.0", "method": method});
    if let Some(params) = params {
        message["params"] = params;
    }
    message
}

/// One incoming message, sorted by the keys it has.
#[derive(Debug, PartialEq)]
pub enum Incoming {
    Request { id: Value, method: String, params: Map<String, Value> },
    Notification { method: String, params: Map<String, Value> },
    Response { id: Value, result: Result<Value, Fault> },
}

/// Sorts a parsed message. The error carries the id when one could be read.
pub fn classify(message: Value) -> Result<Incoming, (Option<Value>, Fault)> {
    let Value::Object(mut map) = message else {
        return Err((None, Fault::new(INVALID_REQUEST, "A message must be a JSON object")));
    };
    let raw_id = map.remove("id");
    let id = raw_id.clone().filter(valid_id);
    let fail = |text: &str| Err((id.clone(), Fault::new(INVALID_REQUEST, text)));
    if map.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return fail("A message must have \"jsonrpc\": \"2.0\"");
    }
    if let Some(method) = map.remove("method") {
        let Value::String(method) = method else { return fail("The method must be a string") };
        let params = match map.remove("params") {
            None => Map::new(),
            Some(Value::Object(params)) => params,
            Some(_) => return Err((id, Fault::params("params must be an object"))),
        };
        return match (raw_id, id) {
            (None, _) => Ok(Incoming::Notification { method, params }),
            (Some(_), Some(id)) => Ok(Incoming::Request { id, method, params }),
            (Some(_), None) => Err((None, Fault::new(INVALID_REQUEST, "The id must be a string or an integer"))),
        };
    }
    match (map.remove("result"), map.remove("error")) {
        (Some(_), Some(_)) => fail("A response has either a result or an error, not both"),
        (Some(result), None) => match id {
            Some(id) => Ok(Incoming::Response { id, result: Ok(result) }),
            None => fail("A response needs the id of its request"),
        },
        (None, Some(error)) => {
            let fault = Fault {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(INTERNAL),
                message: error.get("message").and_then(Value::as_str).unwrap_or("").to_owned(),
                data: error.get("data").cloned(),
            };
            Ok(Incoming::Response { id: id.unwrap_or(Value::Null), result: Err(fault) })
        }
        (None, None) => fail("A message needs a method, a result or an error"),
    }
}

fn valid_id(id: &Value) -> bool {
    match id {
        Value::String(_) => true,
        Value::Number(n) => n.is_i64() || n.is_u64(),
        _ => false,
    }
}

/// Ids are compared with their JSON type, so 1 and "1" differ.
pub fn id_key(id: &Value) -> String {
    id.to_string()
}

/// The first `limit` characters, with an ellipsis when something was cut.
pub fn clip(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_messages() {
        for id in [json!(1), json!("1"), json!("abc")] {
            let message = json!({"jsonrpc": "2.0", "id": id, "method": "ping"});
            assert_eq!(classify(message), Ok(Incoming::Request { id, method: "ping".into(), params: Map::new() }));
        }
        assert!(matches!(classify(json!({"jsonrpc": "2.0", "method": "x"})), Ok(Incoming::Notification { .. })));
        assert!(matches!(classify(json!({"jsonrpc": "2.0", "id": 4, "result": {}})), Ok(Incoming::Response { .. })));
        assert!(matches!(classify(json!({"jsonrpc": "2.0", "id": 4, "error": {"code": 1, "message": ""}})), Ok(Incoming::Response { .. })));
    }

    #[test]
    fn null_id_is_an_invalid_request() {
        let (id, fault) = classify(json!({"jsonrpc": "2.0", "id": null, "method": "ping"})).unwrap_err();
        assert_eq!((id, fault.code), (None, INVALID_REQUEST));
        assert_eq!(classify(json!({"jsonrpc": "2.0", "id": 1.5, "method": "ping"})).unwrap_err().1.code, INVALID_REQUEST);
    }

    #[test]
    fn faults_keep_a_readable_id() {
        assert_eq!(classify(json!({"id": 7, "method": "ping"})).unwrap_err().0, Some(json!(7)));
        assert_eq!(classify(json!({"jsonrpc": "2.0", "id": 7, "method": "ping", "params": []})).unwrap_err().1.code, INVALID_PARAMS);
        for bad in [json!([]), json!(3), json!({"jsonrpc": "2.0"}), json!({"jsonrpc": "2.0", "id": 1, "result": 1, "error": {}})] {
            assert_eq!(classify(bad).unwrap_err().1.code, INVALID_REQUEST);
        }
    }

    #[test]
    fn versions_are_ordered() {
        assert!(Version::V2024_11 < Version::V2025_03 && Version::V2025_11 < Version::V2026_07);
        assert_eq!(Version::legacy("2025-06-18"), Some(Version::V2025_06));
        assert_eq!(Version::legacy(MODERN), None);
    }
}
