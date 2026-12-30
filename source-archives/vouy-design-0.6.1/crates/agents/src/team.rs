//! Several agents on one request. The first one splits the work by frames and starts the others.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vouy_design_core::doc::{Document, NodeId, NodeKind};
use vouy_design_core::tools::{Reply, Tool, ToolError};
use zeron_harness::CancellationToken;

use crate::desk::{Shared, hold};
use crate::{NAMES, Note};

/// Shorter than what clients wait for an answer.
const WAIT: Duration = Duration::from_secs(40);
const MAX_TASK: usize = 8000;
const MAX_FRAMES: usize = 50;

#[derive(Clone, PartialEq)]
enum State {
    Working,
    Done(String),
    Failed(String),
}

struct Helper {
    task: String,
    state: State,
    stop: CancellationToken,
    /// The end of this helper was passed on to the first agent.
    reported: bool,
}

/// What starting a helper needs.
pub(crate) struct Start {
    pub member: usize,
    pub prompt: String,
    pub stop: CancellationToken,
}

type Starter = Box<dyn Fn(Start) + Send + Sync>;

pub(crate) struct Team {
    shared: Arc<Shared>,
    /// How many may work at once, the first agent included.
    size: usize,
    stop: CancellationToken,
    start: Starter,
    helpers: Mutex<BTreeMap<usize, Helper>>,
    changed: Condvar,
}

impl Team {
    pub fn new(shared: Arc<Shared>, size: usize, stop: CancellationToken, start: impl Fn(Weak<Self>, Start) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new_cyclic(|own: &Weak<Self>| {
            let own = own.clone();
            Self { shared, size, stop, start: Box::new(move |s| start(own.clone(), s)), helpers: Mutex::default(), changed: Condvar::new() }
        })
    }

    pub fn tools() -> Vec<Tool> {
        let tool = |name, description, schema| Tool { name, description, schema, read_only: false };
        vec![
            tool(
                "design_team_start",
                "Starts helpers that work at the same time as you, each inside its own frames. Make the empty frames and the shared colors, text styles and components first, \
                 so that all parts fit together. A helper knows only what you write in its task. Do not change the frames of a helper while it works.",
                json!({"type": "object", "additionalProperties": false, "required": ["helpers"], "properties": {
                    "helpers": {"type": "array", "minItems": 1, "maxItems": NAMES.len() - 1, "items": {
                        "type": "object", "additionalProperties": false, "required": ["task", "frames"], "properties": {
                            "task": {"type": "string", "minLength": 1, "maxLength": MAX_TASK, "description": "Everything the helper needs: what to design, the content, the look, and which styles and components to use"},
                            "label": {"type": "string", "maxLength": 60, "description": "The task in two to five words, for the person"},
                            "frames": {"type": "array", "minItems": 1, "maxItems": MAX_FRAMES, "items": {"type": "integer", "minimum": 1}, "description": "Ids of the frames that the helper fills"}
                        }}}
                }}),
            ),
            tool(
                "design_team_wait",
                "Waits until a helper is done and tells what each one does. Call it again while some still work. Then look at the whole design and fix what does not fit together.",
                json!({"type": "object", "additionalProperties": false, "properties": {}}),
            ),
            tool(
                "design_team_stop",
                "Stops a helper. What it has drawn stays.",
                json!({"type": "object", "additionalProperties": false, "required": ["name"], "properties": {"name": {"type": "string"}}}),
            ),
        ]
    }

    /// `None` when this is not a tool for teams.
    pub fn call(&self, name: &str, args: &Value) -> Option<Result<Reply, ToolError>> {
        Some(match name {
            "design_team_start" => self.begin(args).map(Reply::from),
            "design_team_wait" => Ok(self.wait().into()),
            "design_team_stop" => self.halt(args["name"].as_str().unwrap_or_default()).map(Reply::from),
            _ => return None,
        })
    }

    pub fn working(&self) -> usize {
        hold(&self.helpers).values().filter(|h| h.state == State::Working).count()
    }

    fn begin(&self, args: &Value) -> Result<Value, ToolError> {
        let doc = self.shared.design_now().ok_or_else(|| ToolError("The design is not open any more.".into()))?;
        let asked = args["helpers"].as_array().map(Vec::as_slice).unwrap_or_default();
        if asked.is_empty() {
            return Err(ToolError("\"helpers\" is empty.".into()));
        }
        let mut helpers = hold(&self.helpers);
        let busy = helpers.values().filter(|h| h.state == State::Working).count();
        if busy + asked.len() + 1 > self.size {
            let free = (self.size - 1).saturating_sub(busy);
            return Err(ToolError(format!("The person allows {} agents at once, you included. {free} more can start now.", self.size)));
        }
        let mut frames = hold(&self.shared.frames);
        let mut plan: Vec<(usize, String, String, BTreeSet<NodeId>)> = Vec::new();
        for one in asked {
            let task = one["task"].as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| ToolError("A helper needs a task.".into()))?;
            let own: BTreeSet<NodeId> = one["frames"].as_array().into_iter().flatten().filter_map(Value::as_u64).map(NodeId).collect();
            if own.is_empty() {
                return Err(ToolError("A helper needs frames.".into()));
            }
            for id in &own {
                if !matches!(doc.get(*id).map(|n| &n.kind), Some(NodeKind::Frame(_))) {
                    return Err(ToolError(format!("{} is not a frame of this design. Make the frames first.", id.0)));
                }
                if frames.values().chain(plan.iter().map(|p| &p.3)).any(|held| overlap(&doc, held, *id)) {
                    return Err(ToolError(format!("Frame {} belongs to another helper, or lies inside or around one of its frames.", id.0)));
                }
            }
            let taken = |n: &usize| helpers.contains_key(n) || plan.iter().any(|p| p.0 == *n);
            // Names of helpers that are done are used again when all were given out.
            let member = (1..NAMES.len())
                .find(|n| !taken(n))
                .or_else(|| (1..NAMES.len()).find(|n| helpers.get(n).is_some_and(|h| h.state != State::Working) && !plan.iter().any(|p| p.0 == *n)));
            let member = member.ok_or_else(|| ToolError("No more helpers can start.".into()))?;
            let label = one["label"].as_str().map(str::trim).filter(|l| !l.is_empty()).map_or_else(|| short(task), short);
            plan.push((member, task.into(), label, own));
        }
        let mut out = Vec::new();
        for (member, task, label, own) in plan {
            let list: Vec<String> = own.iter().map(|id| format!("{} \"{}\"", id.0, doc.get(*id).map(|n| n.name.as_str()).unwrap_or_default())).collect();
            let prompt = format!(
                "You are {}, a helper of {} in a team that works on one design. Your frames: {}. Change only what is inside them. The others work beside you at the same time.\n\nYour task:\n{task}\n\n\
                 Look at your frames with design_export preview when you are done and fix what is wrong. End with one sentence that says what you made.",
                NAMES[member],
                NAMES[0],
                list.join(", ")
            );
            let stop = self.stop.child_token();
            helpers.insert(member, Helper { task: label.clone(), state: State::Working, stop: stop.clone(), reported: false });
            frames.insert(member, own);
            self.shared.send(Note::Joined { run: self.shared.run, member, task: label.clone() });
            out.push(json!({"name": NAMES[member], "task": label}));
            (self.start)(Start { member, prompt, stop });
        }
        Ok(json!({"started": out, "next": "Use design_team_wait."}))
    }

    /// A helper has ended. Its frames are free again.
    pub fn ended(&self, member: usize, result: Result<String, String>) {
        hold(&self.shared.frames).remove(&member);
        let failed = result.as_ref().err().cloned();
        if let Some(helper) = hold(&self.helpers).get_mut(&member) {
            helper.state = match result {
                Ok(text) => State::Done(text),
                Err(why) => State::Failed(why),
            };
        }
        self.shared.send(Note::Left { run: self.shared.run, member, failed });
        self.changed.notify_all();
    }

    fn wait(&self) -> Value {
        let until = Instant::now() + WAIT;
        let mut helpers = hold(&self.helpers);
        while !self.stop.is_cancelled()
            && helpers.values().any(|h| h.state == State::Working)
            && !helpers.values().any(|h| h.state != State::Working && !h.reported)
        {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            helpers = self.changed.wait_timeout(helpers, left.min(Duration::from_millis(500))).unwrap_or_else(PoisonError::into_inner).0;
        }
        let rows: Vec<Value> = helpers
            .iter_mut()
            .map(|(member, h)| {
                let mut row = json!({"name": NAMES[*member], "task": h.task});
                match &h.state {
                    State::Working => row["state"] = json!("working"),
                    State::Done(text) => {
                        row["state"] = json!("done");
                        row["result"] = json!(text);
                    }
                    State::Failed(why) => {
                        row["state"] = json!("failed");
                        row["why"] = json!(why);
                    }
                }
                h.reported |= h.state != State::Working;
                row
            })
            .collect();
        let working = helpers.values().filter(|h| h.state == State::Working).count();
        json!({"helpers": rows, "working": working, "next": if working > 0 { "Call design_team_wait again." } else { "All helpers are done. Look at the whole design." }})
    }

    fn halt(&self, name: &str) -> Result<Value, ToolError> {
        let member = NAMES.iter().position(|n| n.eq_ignore_ascii_case(name)).unwrap_or_default();
        if self.stop_helper(member) { Ok(json!({"stopped": NAMES[member]})) } else { Err(ToolError(format!("There is no helper \"{name}\" at work."))) }
    }

    pub fn stop_helper(&self, member: usize) -> bool {
        match hold(&self.helpers).get(&member) {
            Some(h) if h.state == State::Working => {
                h.stop.cancel();
                true
            }
            _ => false,
        }
    }

    /// Blocks no thread of the runtime for long: the first agent has ended and its helpers may still work.
    pub async fn finished(&self) {
        while self.working() > 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

/// Whether `id` is one of `held`, or lies inside or around one.
fn overlap(doc: &Document, held: &BTreeSet<NodeId>, id: NodeId) -> bool {
    let up = |from: NodeId| std::iter::successors(Some(from), |id| doc.get(*id).and_then(|n| n.parent)).take(200).collect::<Vec<_>>();
    up(id).iter().any(|i| held.contains(i)) || held.iter().any(|h| up(*h).contains(&id))
}

fn short(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim().trim_end_matches('.');
    if line.chars().count() <= 60 { line.into() } else { format!("{}…", line.chars().take(57).collect::<String>().trim_end()) }
}
