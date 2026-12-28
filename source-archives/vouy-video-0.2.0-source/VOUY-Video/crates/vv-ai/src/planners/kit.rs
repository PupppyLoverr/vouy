//! What every planner needs: a working copy that commands run on, and small helpers.
//!
//! A step may only use ids that were made in the same step or in a required one, so that any other step can be switched off.

use crate::{AiError, Plan, Result, Step};
use std::sync::Arc;
use vv_core::*;

/// A plan in the making. Every command runs on the copy first, so ids in later commands are right.
pub(crate) struct Draft {
    pub project: Project,
    pub plan: Plan,
}

impl Draft {
    pub fn new(project: &Project, title: impl Into<String>) -> Self {
        Draft { project: project.clone(), plan: Plan { title: title.into(), base_next_id: project.next_id, ..Default::default() } }
    }

    pub fn step(&mut self, title: impl Into<String>, reason: impl Into<String>, confidence: f32) -> &mut Step {
        self.plan.steps.push(Step { title: title.into(), reason: reason.into(), confidence: confidence.clamp(0.0, 1.0), ..Default::default() });
        self.plan.steps.last_mut().unwrap()
    }

    pub fn last(&mut self) -> &mut Step {
        if self.plan.steps.is_empty() {
            self.step("Edit", "", 1.0);
        }
        self.plan.steps.last_mut().unwrap()
    }

    /// Runs a command on the copy and adds it to the last step. The draft is of no use after an error.
    pub fn run(&mut self, command: Command) -> Result<Outcome> {
        let out = ops::apply(&mut self.project, &command).map_err(|e| AiError::Failed(e.to_string()))?;
        self.last().commands.push(command);
        Ok(out)
    }

    /// Like `run`, for edits the plan can live without. The copy stays as it was when the edit fails.
    pub fn attempt(&mut self, command: Command) -> Option<Outcome> {
        let before = self.project.clone();
        let out = self.run(command).ok();
        if out.is_none() {
            self.project = before;
        }
        out
    }

    /// Adds an asset to the project, or finds it when it is already there.
    pub fn add_media(&mut self, item: &MediaItem, bin: Option<Id>) -> Result<Id> {
        self.run(Command::AddMedia { item: Box::new(MediaItem { id: 0, bin, ..item.clone() }) }).map(|o| o.first())
    }

    pub fn warn(&mut self, text: impl Into<String>) {
        let t = text.into();
        if !t.is_empty() && !self.plan.warnings.contains(&t) {
            self.plan.warnings.push(t);
        }
    }

    /// Adds a plan that was made for the current copy.
    pub fn absorb(&mut self, plan: Plan) -> Result<()> {
        for s in plan.steps {
            self.plan.steps.push(Step { commands: vec![], ..s.clone() });
            for c in s.commands {
                self.run(c)?;
            }
        }
        plan.warnings.into_iter().for_each(|w| self.warn(w));
        self.plan.later.extend(plan.later);
        if !plan.summary.is_empty() {
            if !self.plan.summary.is_empty() {
                self.plan.summary.push(' ');
            }
            self.plan.summary.push_str(&plan.summary);
        }
        Ok(())
    }

    pub fn sequence(&self, id: Id) -> Result<Arc<Sequence>> {
        sequence(&self.project, id)
    }

    pub fn finish(mut self, summary: impl Into<String>) -> Plan {
        self.plan.steps.retain(|s| !s.commands.is_empty());
        let s = summary.into();
        if !s.is_empty() {
            self.plan.summary = s;
        }
        self.plan.summary = lead(&self.plan.summary, &self.plan.warnings);
        self.plan
    }
}

/// A summary that begins with what could not be done, so that nobody has to read a long list of steps to find it.
pub(crate) fn lead(summary: &str, warnings: &[String]) -> String {
    let Some(first) = warnings.first() else { return summary.to_string() };
    // A summary that was led before starts with notes. They come off first.
    let mut rest = summary.trim_start();
    loop {
        let before = rest;
        for w in warnings {
            rest = rest.strip_prefix(w.as_str()).map_or(rest, str::trim_start);
        }
        if rest.starts_with("And ")
            && let Some((count, after)) = rest.split_once('.')
            && (count.ends_with(" more note below") || count.ends_with(" more notes below"))
        {
            rest = after.trim_start();
        }
        if rest == before {
            break;
        }
    }
    let more = match warnings.len() - 1 {
        0 => String::new(),
        1 => " And 1 more note below.".into(),
        n => format!(" And {n} more notes below."),
    };
    format!("{first}{more} {rest}").trim_end().to_string()
}

/// 0 means the active sequence.
pub(crate) fn sequence(p: &Project, id: Id) -> Result<Arc<Sequence>> {
    let id = if id == 0 { p.active_sequence } else { id };
    p.sequence(id).cloned().ok_or_else(|| AiError::Invalid("That sequence does not exist.".into()))
}

pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// `2:05` or `8.4 s` for short lengths.
pub(crate) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0);
    if s < 59.95 {
        let t = format!("{s:.1}");
        return format!("{} s", t.strip_suffix(".0").unwrap_or(&t));
    }
    let r = s.round() as i64;
    if r >= 3600 { format!("{}:{:02}:{:02}", r / 3600, r / 60 % 60, r % 60) } else { format!("{}:{:02}", r / 60, r % 60) }
}

/// A length in whole seconds, such as `0:08`.
pub(crate) fn whole(seconds: f64) -> String {
    let r = seconds.max(0.0).round() as i64;
    if r >= 3600 { format!("{}:{:02}:{:02}", r / 3600, r / 60 % 60, r % 60) } else { format!("{}:{:02}", r / 60, r % 60) }
}

/// A place on the timeline, such as `0:12`.
pub(crate) fn place(rate: Rate, frame: i64) -> String {
    let s = rate.seconds(frame).max(0.0);
    let r = s.floor() as i64;
    if r >= 3600 { format!("{}:{:02}:{:02}", r / 3600, r / 60 % 60, r % 60) } else { format!("{}:{:02}", r / 60, r % 60) }
}

/// Small repeatable random numbers.
#[derive(Clone, Copy)]
pub(crate) struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x51ab_2c4d_9e10_77f3)
    }
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub(crate) fn map<const N: usize>(items: [(&str, Value); N]) -> ParamMap {
    items.into_iter().map(|(k, v)| (k.to_string(), Param::from(v))).collect()
}

/// A param with keyframes at clip frames. Keys that fall on the same frame keep the last value.
pub(crate) fn keyed(keys: impl IntoIterator<Item = (i64, Value, Ease)>) -> Param {
    let mut p = Param::from(0.0);
    for (t, v, e) in keys {
        p.set_key(t, v, Some(e));
    }
    if let Some(k) = p.keys.first() {
        p.value = k.v.clone();
    }
    p
}
