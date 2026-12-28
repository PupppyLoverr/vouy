//! Connects the editor to other MCP servers and to media generation services. Nothing is contacted until the user
//! adds a connection, and a provider only shows as connected after a real check.

pub mod activity;
pub mod ai;
pub mod client;
pub mod credentials;
pub mod identity;
pub mod permissions;
pub mod programs;
pub mod providers;
pub mod registry;

mod net;
mod redact;
mod settings;
mod sse;
#[cfg(test)]
mod testing;

pub use redact::redact;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, thiserror::Error)]
pub enum ConnectError {
    #[error("{0}")]
    Invalid(String),
    #[error("Could not reach {who}: {reason}")]
    Unreachable { who: String, reason: String },
    #[error("{who} refused the key. Check it in Connections.")]
    Unauthorized { who: String },
    #[error("{who} answered with an error: {reason}")]
    Remote { who: String, reason: String },
    #[error("This needs your approval first.")]
    NeedsApproval,
    /// The user or a rule said no. Holds the whole message.
    #[error("{0}")]
    Refused(String),
    #[error("Cancelled")]
    Cancelled,
}

pub type Result<T> = std::result::Result<T, ConnectError>;

/// How to reach an MCP server.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case")]
pub enum Endpoint {
    /// Starts a program on this machine. Needs approval the first time and whenever the command changes.
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        /// Plain values, or `credential:<name>` to take one from the credential store.
        #[serde(default)]
        env: std::collections::BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: std::collections::BTreeMap<String, String>,
        /// Sign in with OAuth in the browser.
        #[serde(default)]
        oauth: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    #[default]
    Off,
    Connecting,
    /// A handshake or an account check really worked.
    Connected,
    NeedsSignIn,
    NeedsApproval,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Server {
    pub name: String,
    pub endpoint: Endpoint,
    pub enabled: bool,
    /// Tools the user allowed without asking each time.
    #[serde(default)]
    pub allowed_tools: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ServerState {
    pub name: String,
    pub status: Status,
    pub message: String,
    pub server: Option<(String, String)>,
    pub protocol: Option<String>,
    pub tools: Vec<RemoteTool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RemoteTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
    pub destructive: bool,
}
