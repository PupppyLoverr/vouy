mod list;

use serde_json::Value;

use super::Answer;
use crate::app::{App, Route, Screen};

pub fn build(route: &Route) -> Option<Box<dyn Screen>> {
    Some(match route {
        Route::Tasks => Box::new(list::Tasks),
        _ => return None,
    })
}

pub fn demo(op: &str, ask: &Value) -> Answer {
    let _ = (op, ask);
    None
}

pub fn preview(name: &str, app: &mut App) -> bool {
    match name {
        "XTasks" => app.open(Route::Tasks),
        _ => return false,
    }
    true
}
