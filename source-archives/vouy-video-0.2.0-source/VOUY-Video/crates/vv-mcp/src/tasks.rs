//! Calls that go on after their request was answered.

use crate::ask::{Answer, InputRequest};
use crate::hub::{Event, Hub};
use crate::rpc::Fault;
use crate::state::{random_id, timestamp};
use parking_lot::{Condvar, Mutex};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

const LIFETIME: Duration = Duration::from_secs(24 * 3600);
const POLL_MS: u64 = 1000;
const MAX_RUNNING: usize = 48;
const MAX_KEPT: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Status {
    Working,
    Completed,
    Failed,
    Cancelled,
}

pub struct Task {
    pub id: String,
    created: SystemTime,
    cancelled: Arc<AtomicBool>,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    status: Status,
    message: String,
    updated: SystemTime,
    reported: Instant,
    outcome: Option<Value>,
    asks: Vec<(String, InputRequest)>,
    answers: HashMap<String, Answer>,
    keys: HashSet<String>,
}

impl Task {
    /// The fields of `tasks/get`, without `resultType`.
    pub fn describe(&self) -> Map<String, Value> {
        self.describe_state(&self.state.lock())
    }

    fn describe_state(&self, state: &State) -> Map<String, Value> {
        let waiting = state.status == Status::Working && !state.asks.is_empty();
        let status = match state.status {
            Status::Working if waiting => "input_required",
            Status::Working => "working",
            Status::Completed => "completed",
            Status::Failed => "failed",
            Status::Cancelled => "cancelled",
        };
        let mut out = Map::new();
        out.insert("taskId".into(), self.id.as_str().into());
        out.insert("status".into(), status.into());
        if !state.message.is_empty() {
            out.insert("statusMessage".into(), state.message.as_str().into());
        }
        out.insert("createdAt".into(), timestamp(self.created).into());
        out.insert("lastUpdatedAt".into(), timestamp(state.updated).into());
        out.insert("ttlMs".into(), (LIFETIME.as_millis() as u64).into());
        out.insert("pollIntervalMs".into(), POLL_MS.into());
        if waiting {
            let asks: Map<String, Value> = state.asks.iter().map(|(key, ask)| (key.clone(), ask.message())).collect();
            out.insert("inputRequests".into(), asks.into());
        }
        match (state.status, &state.outcome) {
            (Status::Completed, Some(result)) => drop(out.insert("result".into(), result.clone())),
            (Status::Failed, Some(error)) => drop(out.insert("error".into(), error.clone())),
            _ => {}
        }
        out
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

#[derive(Default)]
pub struct Tasks {
    all: Mutex<HashMap<String, Arc<Task>>>,
}

impl Tasks {
    /// `None` when too many are running. The call then goes on as an ordinary one.
    pub fn create(&self, message: &str, cancelled: Arc<AtomicBool>) -> Option<Arc<Task>> {
        let now = SystemTime::now();
        let state = State {
            status: Status::Working,
            message: message.into(),
            updated: now,
            reported: Instant::now(),
            outcome: None,
            asks: vec![],
            answers: HashMap::new(),
            keys: HashSet::new(),
        };
        let task = Arc::new(Task { id: random_id(), created: now, cancelled, state: Mutex::new(state), changed: Condvar::new() });
        let mut all = self.all.lock();
        let mut finished: Vec<(SystemTime, String)> = Vec::new();
        let mut running = 0;
        all.retain(|id, task| {
            let state = task.state.lock();
            if state.status == Status::Working {
                running += 1;
                return true;
            }
            let fresh = now.duration_since(task.created).unwrap_or_default() < LIFETIME;
            if fresh {
                finished.push((state.updated, id.clone()));
            }
            fresh
        });
        if running >= MAX_RUNNING {
            return None;
        }
        if finished.len() >= MAX_KEPT {
            finished.sort();
            for (_, id) in finished.iter().take(finished.len() + 1 - MAX_KEPT) {
                all.remove(id);
            }
        }
        all.insert(task.id.clone(), task.clone());
        Some(task)
    }

    pub fn find(&self, params: &Map<String, Value>) -> Result<Arc<Task>, Fault> {
        let Some(id) = params.get("taskId").and_then(Value::as_str) else {
            return Err(Fault::params("taskId is missing"));
        };
        let all = self.all.lock();
        let known =
            all.get(id).filter(|t| t.state.lock().status == Status::Working || SystemTime::now().duration_since(t.created).unwrap_or_default() < LIFETIME);
        known.cloned().ok_or_else(|| Fault::params("There is no task with this taskId. It may have expired").with(json!({"taskId": id})))
    }

    pub fn knows(&self, id: &str) -> bool {
        self.all.lock().contains_key(id)
    }

    /// Sets the status text. Subscribers hear of it a few times a second at most.
    pub fn report(&self, task: &Task, message: String, hub: &Hub) {
        let mut state = task.state.lock();
        if state.status != Status::Working || state.message == message {
            return;
        }
        state.message = message;
        state.updated = SystemTime::now();
        let tell = state.reported.elapsed() > Duration::from_millis(300);
        if tell {
            state.reported = Instant::now();
            self.publish(task, &state, hub);
        }
    }

    /// Called with the state locked, so that subscribers see the changes in order.
    fn publish(&self, task: &Task, state: &State, hub: &Hub) {
        let params = task.describe_state(state);
        hub.publish(Event::Task(&task.id, &params));
    }

    /// Shows questions in the task and waits for `tasks/update`.
    pub fn ask(&self, task: &Task, questions: &[&InputRequest], hub: &Hub) -> Vec<Answer> {
        let mut state = task.state.lock();
        let mut keys = Vec::new();
        for question in questions {
            // A key may be used only once in the life of a task.
            let mut key = question.key.clone();
            let mut count = 2;
            while !state.keys.insert(key.clone()) {
                key = format!("{}-{count}", question.key);
                count += 1;
            }
            state.asks.push((key.clone(), (*question).clone()));
            keys.push(key);
        }
        state.updated = SystemTime::now();
        self.publish(task, &state, hub);
        while !keys.iter().all(|k| state.answers.contains_key(k)) && !task.is_cancelled() {
            task.changed.wait_for(&mut state, Duration::from_millis(100));
        }
        state.asks.retain(|(key, _)| !keys.contains(key));
        let answers = keys.iter().map(|k| state.answers.remove(k).unwrap_or(Answer::Cancelled)).collect();
        state.updated = SystemTime::now();
        self.publish(task, &state, hub);
        answers
    }

    /// Takes answers. Unknown keys, and answers that do not fit their question, are ignored, so the question stays open.
    pub fn update(&self, task: &Task, responses: &Map<String, Value>) {
        let mut state = task.state.lock();
        let state = &mut *state;
        state.asks.retain(|(key, question)| match responses.get(key).and_then(|raw| question.read(raw)) {
            Some(answer) => {
                state.answers.insert(key.clone(), answer);
                false
            }
            None => true,
        });
        state.updated = SystemTime::now();
        task.changed.notify_all();
    }

    pub fn cancel(&self, task: &Task) {
        let state = task.state.lock();
        if state.status == Status::Working {
            task.cancelled.store(true, Ordering::Relaxed);
            task.changed.notify_all();
        }
    }

    /// Stores the end of the work. An error result after a cancellation counts as cancelled.
    pub fn finish(&self, task: &Task, outcome: Result<Value, Fault>, hub: &Hub) {
        let mut state = task.state.lock();
        let failed = outcome.as_ref().map_or(true, |result| result["isError"] == true);
        state.asks.clear();
        state.updated = SystemTime::now();
        if task.is_cancelled() && failed {
            state.status = Status::Cancelled;
            state.message = "Cancelled".into();
        } else {
            let (status, value) = match outcome {
                Ok(result) => (Status::Completed, result),
                Err(fault) => (Status::Failed, fault.body()),
            };
            state.message = if failed { "Finished with an error" } else { "Finished" }.into();
            (state.status, state.outcome) = (status, Some(value));
        }
        self.publish(task, &state, hub);
    }

    pub fn cancel_all(&self) {
        self.all.lock().values().for_each(|task| self.cancel(task));
    }
}
