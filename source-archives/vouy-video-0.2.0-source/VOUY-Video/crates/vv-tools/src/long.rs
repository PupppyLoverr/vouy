//! Calls that need long work answer in time. The work goes on as a job, and the same call picks it up again.

use crate::{Cx, PERSON, Stop};
use serde_json::json;
use std::time::{Duration, Instant};
use vv_engine::{JobInfo, JobState};

/// How long a call waits for work before it answers that it goes on. Many clients give up after a minute.
const WAIT: Duration = Duration::from_secs(40);

pub(crate) const ARG: crate::args::Spec = ("wait?", "flag", "False: a job at once. True: waits to the end. Default: a job after 40 seconds; the same call goes on.");

impl Cx<'_> {
    /// Until when this call waits for long work. The person, a caller that said so and a part of a batch wait to the end.
    pub fn until(&self) -> Option<Instant> {
        match self.args.flag("wait") {
            Some(false) => Some(self.began),
            Some(true) => None,
            None if self.who == PERSON || self.batch.is_some() => None,
            None => Some(self.began + WAIT),
        }
    }

    /// Waits for work that [`vv_engine::Session::long_job`] started, and takes its result. `before` is the part of the call
    /// that other work took, from 0 to 1.
    pub fn collect(&self, job: u64, before: f64) -> Result<JobInfo, Stop> {
        let s = self.session();
        let part = |j: &JobInfo| before + (1.0 - before) * j.progress;
        let j = s.wait_job_until(job, self.until(), &|j| self.progress(part(j), if j.note.is_empty() { &j.title } else { &j.note })).ok_or("That job does not exist.")?;
        if !j.state.is_over() {
            return Err(self.later(&j, part(&j)));
        }
        s.take_long_job(job);
        match j.state {
            JobState::Done => Ok(j),
            JobState::Cancelled => Err("Cancelled.".into()),
            _ => Err(j.error.unwrap_or_else(|| "It did not work.".into()).into()),
        }
    }

    /// The answer of a call whose work is not done.
    pub fn later(&self, j: &JobInfo, part: f64) -> Stop {
        let doing = if j.note.is_empty() { &j.title } else { &j.note };
        Stop::Later(json!({
            "state": "running",
            "job": j.id,
            "progress": crate::args::round(part),
            "doing": doing,
            "next": "The work goes on by itself and nothing is changed yet. Send the same call again for the result: it goes on where this one stopped. job_status shows how far it is, and stops it.",
        }))
    }
}
