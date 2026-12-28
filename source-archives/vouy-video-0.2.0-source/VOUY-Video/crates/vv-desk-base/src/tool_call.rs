//! A tool of the agents, used by the person. What a button makes this way is what an agent gets from the same tool.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use gpui::{App, Context};
use serde_json::Value as Json;
use vv_engine::JobState;
use vv_engine::library::recipes::{Book, Recipe};
use vv_mcp::{CallContext, Content};

use crate::agents;
use crate::state::{AppState, app};

/// Runs a tool in the background, as a job that can be stopped at the top of the window. `then` gets the answer, or why
/// there is none. That is empty when the person stopped it.
pub fn run(title: &str, name: &'static str, arguments: Json, then: impl FnOnce(&mut AppState, Result<Json, String>, &mut Context<AppState>) + 'static, cx: &mut App) {
    let tools = agents::app(cx);
    let job = tools.session.clone().run_job(title, "generate", move |handle| {
        let (tx, rx) = std::sync::mpsc::channel::<(f64, String)>();
        let mut call = CallContext::detached();
        call.progress = Arc::new(move |at, of, note| _ = tx.send((at / of.unwrap_or(1.), note.to_owned())));
        let stop = call.cancelled.clone();
        let result = std::thread::scope(|s| {
            let work = s.spawn(|| tools.call("user", name, &arguments, &call));
            let mut last = (0., String::new());
            while !work.is_finished() {
                if let Ok(next) = rx.recv_timeout(Duration::from_millis(60)) {
                    last = next;
                }
                if !handle.progress(last.0, &last.1) {
                    stop.store(true, Ordering::Relaxed);
                }
            }
            work.join()
        });
        let result = result.map_err(|_| "The work ended unexpectedly.".to_owned())?;
        if !result.is_error {
            return Ok(result.structured.unwrap_or(Json::Null));
        }
        Err(result.content.into_iter().find_map(|c| if let Content::Text(t) = c { Some(t) } else { None }).unwrap_or_else(|| "It could not be made.".into()))
    });
    app(cx).update(cx, |s, cx| {
        s.run(
            move |session| match session.wait_job(job, &|_| true) {
                Some(j) if j.state == JobState::Done => Ok(j.result),
                Some(j) if j.state == JobState::Failed => Err(j.error.unwrap_or_else(|| "It could not be made.".into())),
                _ => Err(String::new()),
            },
            then,
            cx,
        )
    });
}

/// The recipes that are offered: the built-in ones and those of the person. The ones that are kept back still work for
/// somebody who asks for them by name.
pub fn recipes(session: &vv_engine::Session) -> Vec<Arc<Recipe>> {
    Book::with(&session.folders().data.join("recipes")).iter().filter(|r| r.kept_back.is_empty()).cloned().collect()
}

/// A file of rows, from which a chart is drawn. It is no footage.
pub fn is_table(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["csv", "tsv"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
