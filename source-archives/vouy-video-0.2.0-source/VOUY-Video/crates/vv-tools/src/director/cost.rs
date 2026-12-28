//! The one gate for the money. Every request of the built-in AI asks here before it is sent.

use crate::assistant::{Limits, Question};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vv_connect::ai::{Budget, Entry, Usage};
use vv_core::control::Asks;

/// A request is not sent when the budget leaves less room than this for its answer.
const SMALLEST_ANSWER: u64 = 512;

/// How many tokens a budget leaves for the answer to a request that reads `next`. None means that no budget holds. The
/// question comes back when the request would cross the budget: then it must not be sent.
pub fn may_send(entry: &Entry, limits: &Limits, used: &Usage, next: u64) -> Result<Option<u64>, Question> {
    let asks = || Question::Budget { used: *used, cost: words(entry, used), next, limits: *limits };
    let (budget, prices) = (limits.budget, &entry.connection.prices);
    if !budget.is_set() {
        // A model on this computer costs nothing. A service outside it gets nothing without a budget.
        return if entry.connection.local() { Ok(None) } else { Err(asks()) };
    }
    let in_tokens = budget.tokens.map(|most| most.saturating_sub(used.tokens().saturating_add(next)));
    let in_money = match (budget.money, used.cost(prices), prices.input, prices.output) {
        (Some(most), Some(spent), Some(input), Some(output)) => {
            let left = most - spent - next as f64 * input / 1_000_000.0;
            Some(if left <= 0.0 { 0 } else if output > 0.0 { (left / output * 1_000_000.0) as u64 } else { u64::MAX })
        }
        // A budget in money cannot be kept without prices, so nothing is sent on it alone.
        (Some(_), ..) if budget.tokens.is_none() => return Err(Question::NoPrices { connection: entry.connection.name.clone() }),
        _ => None,
    };
    match [in_tokens, in_money].into_iter().flatten().min() {
        Some(room) if room < SMALLEST_ANSWER => Err(asks()),
        room => Ok(room),
    }
}

/// The cost of a usage in words, which is "unknown" when the prices are not known.
pub fn words(entry: &Entry, usage: &Usage) -> String {
    let c = &entry.connection;
    if c.local() && !c.prices.known() { "nothing: the address is on this computer".into() } else { usage.cost_text(&c.prices) }
}

/// Where a film stops and asks the person, whatever is still to do.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StopAt {
    /// Hours of work, waiting for the person not counted.
    pub hours: f64,
    /// Requests to the model, over all stages and scenes.
    pub requests: u32,
    /// What all of them together may use.
    pub budget: Budget,
}

impl StopAt {
    /// Eight hours and 600 requests, inside the budget of the connection.
    pub fn usual(entry: &Entry) -> StopAt {
        StopAt { hours: 8.0, requests: 600, budget: entry.budget }
    }

    /// Room for twice the least that a film needs. `own` is set when the person chose the tokens of the connection
    /// themselves: then they stay as they are. No budget is made where there is none.
    pub fn for_film(entry: &Entry, needs: &super::Estimate, own: bool) -> StopAt {
        let mut stop = StopAt::usual(entry);
        stop.requests = stop.requests.max(needs.requests.0 * 2);
        if let Some(tokens) = stop.budget.tokens.as_mut().filter(|_| !own) {
            *tokens = (*tokens).max((needs.tokens.0 * 2).div_ceil(100_000) * 100_000);
        }
        stop
    }

    pub(super) fn limits(&self) -> Limits {
        Limits { budget: self.budget, steps: u32::MAX, minutes: u32::MAX }
    }
}

pub(crate) const FILE: &str = "director.json";

/// The work on a film as it is kept beside its talks, in the data folder. What a person paid does not go into the film.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Ledger {
    /// Seconds since 1970 when it began. Its talks lie in a folder of this name.
    pub began: u64,
    pub request: String,
    pub asks: Asks,
    pub stop: StopAt,
    pub used: Usage,
    pub requests: u32,
    pub millis: u64,
    /// Talks and steps that are over, so that none is done twice.
    pub finished: Vec<String>,
    pub ended: bool,
}

/// One purse for all the talks of a film. It is written after every request, so that a sudden end forgets no cost.
pub(crate) struct Purse {
    file: PathBuf,
    ledger: Mutex<Ledger>,
    since: Mutex<Option<Instant>>,
}

impl Purse {
    pub(super) fn new(dir: &Path, ledger: Ledger) -> Purse {
        Purse { file: dir.join(FILE), ledger: Mutex::new(ledger), since: Mutex::new(None) }
    }

    pub(super) fn read(dir: &Path) -> Option<Ledger> {
        serde_json::from_slice(&std::fs::read(dir.join(FILE)).ok()?).ok()
    }

    pub(super) fn ledger(&self) -> Ledger {
        self.ledger.lock().clone()
    }

    pub(super) fn change(&self, f: impl FnOnce(&mut Ledger)) -> Result<(), String> {
        let mut l = self.ledger.lock();
        f(&mut l);
        crate::assistant::talk::write(&self.file, &serde_json::to_vec_pretty(&*l).unwrap_or_default()).map_err(|e| e.to_string())
    }

    /// The clock runs while the app works, and stands still while it waits for the person.
    pub(super) fn clock(&self, runs: bool) {
        let mut since = self.since.lock();
        if let Some(from) = since.take() {
            let _ = self.change(|l| l.millis += from.elapsed().as_millis() as u64);
        }
        *since = runs.then(Instant::now);
    }

    pub(super) fn millis(&self) -> u64 {
        self.ledger.lock().millis + self.since.lock().map_or(0, |s| s.elapsed().as_millis() as u64)
    }

    pub fn may_send(&self, entry: &Entry, next: u64) -> Result<Option<u64>, Question> {
        let (stop, requests, used) = {
            let l = self.ledger.lock();
            (l.stop, l.requests, l.used)
        };
        if requests >= stop.requests {
            return Err(Question::Steps { done: requests, limit: stop.requests });
        }
        if self.millis() as f64 >= stop.hours * 3_600_000.0 {
            return Err(Question::Time { minutes: (stop.hours * 60.0).round() as u32 });
        }
        may_send(entry, &stop.limits(), &used, next)
    }

    pub fn count(&self, usage: &Usage) {
        let _ = self.change(|l| {
            l.used.add(usage);
            l.requests += 1;
        });
    }

    pub fn asks(&self, entry: &Entry, next: u64) -> Question {
        let l = self.ledger.lock();
        Question::Budget { used: l.used, cost: words(entry, &l.used), next, limits: l.stop.limits() }
    }
}
