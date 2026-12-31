use serde_json::Value;

use super::Answer;
use crate::app::{App, Route, Screen};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    let _ = route;
    None
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    let _ = (op, ask);
    None
}

pub fn preview(name: &str, app: &mut App) -> bool {
    let _ = (name, app);
    false
}
