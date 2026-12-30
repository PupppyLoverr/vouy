//! Agents that work on designs: which ones there are, how they are started, the tools they get,
//! the team they can form, and the chats that are kept. Nothing here runs before it is asked for.

pub mod catalog;
pub mod chats;
mod desk;
pub mod link;
mod run;
pub mod skills;
mod team;

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use futures::channel::mpsc::UnboundedSender;
use serde_json::{Map, Value};
use vouy_design_core::doc::{Document, NodeId};
pub use zeron_harness::acp_registry;
pub use zeron_proto::{HarnessId as AgentId, Model, ModelOption, ReasoningLevel};

pub use catalog::Agent;
pub use run::{Agents, is_text};

/// The most agents that work on one request, the first one included.
pub const MAX_TEAM: usize = 8;
/// What the members of a team are called. The first one leads.
pub const NAMES: [&str; MAX_TEAM] = ["Ada", "Bo", "Cy", "Di", "Eve", "Fin", "Gus", "Hal"];
/// The name under which agents know the design tools.
pub const SERVER: &str = "vouy_design";

pub type RunId = u64;

/// One request to an agent.
#[derive(Clone, Debug)]
pub struct Order {
    pub run: RunId,
    pub chat: String,
    pub agent: AgentId,
    pub model: Option<String>,
    pub level: Option<ReasoningLevel>,
    pub options: Map<String, Value>,
    pub text: String,
    /// Files that the person added. The agent may read them.
    pub files: Vec<PathBuf>,
    /// The design of the chat. It is open in a window and may have no file yet.
    pub design: PathBuf,
    /// The folder whose designs and pictures the agent may read.
    pub folder: PathBuf,
    pub selection: Vec<(u64, String)>,
    /// The session of the agent that this request continues.
    pub resume: Option<String>,
    /// How many agents may work at once.
    pub team: usize,
}

/// A design after a change was put into its window.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    pub state: u64,
    /// Layers that the person changed at the same time, so that their version stayed.
    pub kept: Vec<String>,
}

/// What an agent does or needs, for the window that shows its chat.
pub enum Note {
    Open {
        path: PathBuf,
        reply: Sender<Option<(Document, u64)>>,
    },
    Save {
        run: RunId,
        member: usize,
        path: PathBuf,
        base: Box<Document>,
        doc: Box<Document>,
        reply: Sender<Result<Saved, String>>,
    },
    /// A member looks at or works on some layers.
    Point {
        run: RunId,
        member: usize,
        path: PathBuf,
        ids: Vec<NodeId>,
        text: String,
    },
    Said {
        run: RunId,
        member: usize,
        what: Said,
    },
    Title {
        run: RunId,
        title: String,
    },
    Joined {
        run: RunId,
        member: usize,
        task: String,
    },
    Left {
        run: RunId,
        member: usize,
        failed: Option<String>,
    },
    Ended {
        run: RunId,
        end: End,
    },
    Catalog(Vec<Agent>),
    Models {
        agent: AgentId,
        models: Result<Vec<Model>, String>,
    },
    Installed {
        agent: String,
        problem: Option<String>,
    },
    Registry(Result<Vec<acp_registry::Entry>, String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Session(String),
    Text(String),
    Thought(String),
    Tool {
        id: u64,
        tool: String,
        subject: String,
    },
    ToolDone {
        id: u64,
        failed: Option<String>,
    },
    Plan(Vec<(String, Progress)>),
    /// Something else than a design tool was used, by an agent that is not locked to them.
    Other {
        id: String,
        tool: String,
        subject: String,
    },
    OtherDone {
        id: String,
        failed: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Waiting,
    Working,
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Done,
    Stopped,
    Failed(String),
}

pub(crate) type Notes = UnboundedSender<Note>;
