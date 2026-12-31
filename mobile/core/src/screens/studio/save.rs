use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};

use super::args;
use crate::app::App;

#[derive(Default)]
struct State {
    stamp: Option<String>,
    busy: bool,
    queue: Vec<Value>,
    held: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Saves(Arc<Mutex<State>>);

impl Saves {
    fn now(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn sync(&self, stamp: &str) {
        let mut me = self.now();
        if !me.busy && me.queue.is_empty() {
            me.stamp = Some(stamp.to_string());
        }
    }

    pub fn push(&self, app: &mut App, path: &str, edit: Value) {
        let server = app.here();
        let held = app.guess_hold(&server, "studio");
        let mut me = self.now();
        me.queue.push(edit);
        me.held.extend(held);
        drop(me);
        self.pump(app, server, path.to_string());
    }

    fn pump(&self, app: &mut App, server: String, path: String) {
        let mut me = self.now();
        if me.busy || me.queue.is_empty() {
            return;
        }
        let mut a = me.queue.remove(0);
        a["op"] = json!("studio.edit");
        a["path"] = json!(path);
        a["stamp"] = json!(me.stamp.clone().unwrap_or_default());
        me.busy = true;
        drop(me);
        let saves = self.clone();
        let work = app.core.call(&server, a);
        app.spawn(work, move |app, got| {
            app.forget_at(&server, "studio");
            let mut me = saves.now();
            me.busy = false;
            match got {
                Ok(v) => {
                    me.stamp = v["stamp"].as_str().map(str::to_string);
                    let last = me.queue.is_empty();
                    let mut held = if last { std::mem::take(&mut me.held) } else { Vec::new() };
                    drop(me);
                    if last {
                        app.guess_at(&server, "studio.read", &args(&path), |old| *old = v);
                        held.extend(app.guess_hold(&server, "studio"));
                        app.guess_done(&held, true);
                    }
                    saves.pump(app, server, path);
                }
                Err(why) => {
                    me.stamp = None;
                    me.queue.clear();
                    let held = std::mem::take(&mut me.held);
                    drop(me);
                    app.guess_done(&held, false);
                    app.sorry(why);
                }
            }
            app.dirty();
        });
    }
}
