use serde_json::{Value, json};

use super::args;
use crate::app::{Cx, Screen};

#[derive(Default)]
pub struct Saves {
    pub stamp: Option<String>,
    busy: bool,
    queue: Vec<Value>,
}

impl Saves {
    pub fn sync(&mut self, stamp: &str) {
        if !self.busy && self.queue.is_empty() {
            self.stamp = Some(stamp.to_string());
        }
    }

    pub fn push<S: Screen>(&mut self, cx: &mut Cx, path: &str, edit: Value, get: fn(&mut S) -> &mut Saves) {
        self.queue.push(edit);
        self.pump(cx, path, get);
    }

    fn pump<S: Screen>(&mut self, cx: &mut Cx, path: &str, get: fn(&mut S) -> &mut Saves) {
        if self.busy || self.queue.is_empty() {
            return;
        }
        let mut a = self.queue.remove(0);
        a["path"] = json!(path);
        a["stamp"] = json!(self.stamp.clone().unwrap_or_default());
        self.busy = true;
        let path = path.to_string();
        cx.post("studio.edit", a, move |s: &mut S, cx, got| {
            let me = get(s);
            me.busy = false;
            match got {
                Ok(v) => {
                    me.stamp = v["stamp"].as_str().map(str::to_string);
                    if me.queue.is_empty() {
                        cx.guess("studio.read", &args(&path), |old| *old = v);
                    }
                    me.pump(cx, &path, get);
                }
                Err(why) => {
                    me.stamp = None;
                    me.queue.clear();
                    cx.forget("studio");
                    cx.sorry(why);
                }
            }
        });
    }
}
